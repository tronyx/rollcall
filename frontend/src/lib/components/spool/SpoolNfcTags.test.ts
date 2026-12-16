// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import SpoolNfcTags from './SpoolNfcTags.svelte';

afterEach(() => vi.unstubAllGlobals());

/** Web NFC with one reader a test can tap a tag on. */
function nfc() {
	const on: Record<string, ((e: unknown) => void)[]> = {};
	vi.stubGlobal(
		'NDEFReader',
		class {
			addEventListener(type: string, fn: (e: unknown) => void) {
				(on[type] ??= []).push(fn);
			}
			async scan() {}
		}
	);
	return {
		tap: (serialNumber: string) =>
			on.reading?.forEach((fn) => fn({ serialNumber, message: { records: [] } }))
	};
}

/** A spool as the server answers it: a body with `status` would read as a whole reply. */
const answer = (spool: Spool) => ({ status: 200, body: spool });

function show(spool: Spool, canEdit = true) {
	const changed = vi.fn();
	render(SpoolNfcTags, { spool, canEdit, onchanged: changed });
	return changed;
}

describe('a spool’s NFC tags', () => {
	it('lists its tags short, and takes one off', async () => {
		const spool = makeSpool({ tag_uids: ['04A23B4C5D6E70', 'AABB'] });
		const asked = fakeServer(() => answer({ ...spool, tag_uids: ['AABB'] }));
		const changed = show(spool);
		expect(screen.getByText('04:A2…6E:70')).toBeTruthy();
		expect(screen.getByText('AA:BB')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Remove tag 04:A2…6E:70' }));
		await waitFor(() => expect(changed).toHaveBeenCalled());
		expect(asked[0]).toMatchObject({
			method: 'DELETE',
			path: `/spools/${spool.id}/tags/04A23B4C5D6E70`
		});
	});

	it('links a scanned tag', async () => {
		const tag = nfc();
		const spool = makeSpool();
		const asked = fakeServer(() => answer({ ...spool, tag_uids: ['04A23B'] }));
		const changed = show(spool);
		await fireEvent.click(screen.getByRole('button', { name: /link a tag/i }));
		tag.tap('04:a2:3b');
		await waitFor(() => expect(changed).toHaveBeenCalled());
		expect(asked[0]).toMatchObject({
			method: 'POST',
			path: `/spools/${spool.id}/tags`,
			body: { uid: '04A23B', move: false }
		});
	});

	it('asks before moving a tag from another spool', async () => {
		const tag = nfc();
		const spool = makeSpool();
		const asked = fakeServer((a) =>
			(a.body as { move: boolean }).move
				? answer({ ...spool, tag_uids: ['04A23B'] })
				: {
						status: 409,
						body: {
							error: { code: 'tag_on_other_spool', message: 'That tag is on Sunlu PLA · Red.' },
							spool: { id: 'other', name: 'Sunlu PLA · Red' }
						}
					}
		);
		const changed = show(spool);
		await fireEvent.click(screen.getByRole('button', { name: /link a tag/i }));
		tag.tap('04:a2:3b');
		await screen.findByText('Move it from Sunlu PLA · Red?');
		expect(changed).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole('button', { name: 'Move' }));
		await waitFor(() => expect(changed).toHaveBeenCalled());
		expect(asked[1].body).toEqual({ uid: '04A23B', move: true });
	});

	it('leaves its messages to the page, outside the list it is a row of', async () => {
		nfc();
		const said = vi.fn();
		const { container } = render(SpoolNfcTags, {
			spool: makeSpool(),
			canEdit: true,
			onchanged: vi.fn(),
			onstatus: said
		});
		await fireEvent.click(screen.getByRole('button', { name: /link a tag/i }));
		expect(said).toHaveBeenLastCalledWith(expect.stringMatching(/hold the nfc tag/i));
		expect(container.querySelector('[role="status"]')).toBeNull();
	});

	it('shows no NFC button without Web NFC, or to someone who may only look', () => {
		show(makeSpool({ tag_uids: ['AABB'] }));
		expect(screen.queryByRole('button', { name: /link a tag/i })).toBeNull();
		cleanup();
		nfc();
		show(makeSpool({ tag_uids: ['AABB'] }), false);
		expect(screen.queryByRole('button', { name: /link a tag|remove/i })).toBeNull();
	});
});
