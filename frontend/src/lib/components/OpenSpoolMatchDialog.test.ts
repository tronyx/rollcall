// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { goto } from '$app/navigation';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeSpool, makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import { session } from '#lib/state/session.svelte.ts';
import { addingFromTag } from '#lib/state/scan.svelte.ts';
import { readOpenSpool } from '#lib/util/openspoolMatch.ts';
import OpenSpoolMatchDialog from './OpenSpoolMatchDialog.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const tag = readOpenSpool({
	protocol: 'openspool',
	type: 'PLA',
	color_hex: '111111',
	brand: 'Prusament',
	min_temp: '200',
	max_temp: '220'
});

afterEach(() => {
	vi.unstubAllGlobals();
	vi.mocked(goto).mockClear();
	session.user = null;
	addingFromTag.draft = null;
});

describe('an OpenSpool tag Rollcall did not write', () => {
	it('lists the spools that fit, and nothing else', async () => {
		session.user = makeUser('member');
		const black = makeSpool({ color_name: 'Galaxy Black' });
		const white = makeSpool({ color_name: 'White', color_hex: '#FFFFFF', color_hexes: [] });
		fakeServer((a) => (a.path.startsWith('/spools') ? [white, black] : []));
		render(OpenSpoolMatchDialog, { tag });
		const link = await screen.findByRole('link', { name: /Galaxy Black/ });
		expect(link.getAttribute('href')).toContain(`/spools/${black.id}`);
		expect(screen.queryByRole('link', { name: /White/ })).toBeNull();
	});

	it('keeps the label code out of the part that truncates', async () => {
		session.user = makeUser('member');
		const black = makeSpool({ color_name: 'Galaxy Black', label_code: 'R-0042' });
		fakeServer((a) => (a.path.startsWith('/spools') ? [black] : []));
		render(OpenSpoolMatchDialog, { tag });
		const link = await screen.findByRole('link', { name: /Galaxy Black/ });
		const code = [...link.querySelectorAll('span')].find((s) => s.textContent === '#R-0042');
		expect(code?.className).toContain('shrink-0');
		expect(link.querySelector('.truncate')?.textContent).not.toContain('R-0042');
	});

	it('links the tag to the spool you pick', async () => {
		session.user = makeUser('member');
		const black = makeSpool({ color_name: 'Galaxy Black' });
		const asked = fakeServer((a) =>
			a.method === 'POST'
				? { status: 200, body: black }
				: a.path.startsWith('/spools')
					? [black]
					: []
		);
		render(OpenSpoolMatchDialog, { tag, serial: '04A23B' });
		await fireEvent.click(await screen.findByRole('link', { name: /Galaxy Black/ }));
		await waitFor(() => expect(goto).toHaveBeenCalledWith(`/spools/${black.id}`));
		expect(asked.find((a) => a.method === 'POST')).toMatchObject({
			path: `/spools/${black.id}/tags`,
			body: { uid: '04A23B', move: false }
		});
	});

	it('asks before moving the tag from another spool', async () => {
		session.user = makeUser('member');
		const black = makeSpool({ color_name: 'Galaxy Black' });
		const asked = fakeServer((a) => {
			if (a.method !== 'POST') return a.path.startsWith('/spools') ? [black] : [];
			return (a.body as { move: boolean }).move
				? { status: 200, body: black }
				: {
						status: 409,
						body: {
							error: { code: 'tag_on_other_spool', message: 'That tag is on Red.' },
							spool: { id: 'other', name: 'Sunlu PLA · Red' }
						}
					};
		});
		render(OpenSpoolMatchDialog, { tag, serial: '04A23B' });
		await fireEvent.click(await screen.findByRole('link', { name: /Galaxy Black/ }));
		await screen.findByText('Move it from Sunlu PLA · Red?');
		expect(goto).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole('button', { name: 'Move' }));
		await waitFor(() => expect(goto).toHaveBeenCalledWith(`/spools/${black.id}`));
		expect(asked.filter((a) => a.method === 'POST').map((a) => a.body)).toEqual([
			{ uid: '04A23B', move: false },
			{ uid: '04A23B', move: true }
		]);
	});

	it('says so when the tag can’t be linked, and opens the spool when asked', async () => {
		session.user = makeUser('member');
		const black = makeSpool({ color_name: 'Galaxy Black' });
		fakeServer((a) =>
			a.method === 'POST'
				? refusal(403, 'forbidden', "That tag is on a spool you can't change.")
				: a.path.startsWith('/spools')
					? [black]
					: []
		);
		render(OpenSpoolMatchDialog, { tag, serial: '04A23B' });
		await fireEvent.click(await screen.findByRole('link', { name: /Galaxy Black/ }));
		const said = await screen.findByRole('alert');
		expect(said.textContent).toMatch(/isn't linked.*spool you can't change/);
		expect(goto).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole('button', { name: 'Open it anyway' }));
		expect(goto).toHaveBeenCalledWith(`/spools/${black.id}`);
	});

	it('offers a new spool filled in from the tag when none fit', async () => {
		session.user = makeUser('member');
		fakeServer(() => []);
		render(OpenSpoolMatchDialog, { tag });
		expect(await screen.findByText('None of your spools fit it.')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Add as a new spool' }));
		expect(addingFromTag.draft).toMatchObject({ brand_name: 'Prusament', color_hex: '#111111' });
	});
});
