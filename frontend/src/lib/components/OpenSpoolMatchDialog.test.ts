// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeSpool, makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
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

	it('offers a new spool filled in from the tag when none fit', async () => {
		session.user = makeUser('member');
		fakeServer(() => []);
		render(OpenSpoolMatchDialog, { tag });
		expect(await screen.findByText('None of your spools fit it.')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Add as a new spool' }));
		expect(addingFromTag.draft).toMatchObject({ brand_name: 'Prusament', color_hex: '#111111' });
	});
});
