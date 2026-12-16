// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import NfcWriteButton from './NfcWriteButton.svelte';

/** Web NFC with one reader a test can tap a tag on; it keeps what's written. */
function nfc(writing: () => Promise<void> = async () => {}) {
	const on: Record<string, ((e: unknown) => void)[]> = {};
	const written: unknown[] = [];
	vi.stubGlobal(
		'NDEFReader',
		class {
			addEventListener(type: string, fn: (e: unknown) => void) {
				(on[type] ??= []).push(fn);
			}
			async scan() {}
			async write(message: unknown) {
				await writing();
				written.push(message);
			}
		}
	);
	return {
		written,
		tap: (serialNumber: string) =>
			on.reading?.forEach((fn) => fn({ serialNumber, message: { records: [] } }))
	};
}

const tag = { protocol: 'openspool', version: '1.0', type: 'PLA', brand: 'Sunlu' } as never;

afterEach(() => vi.unstubAllGlobals());

describe('NfcWriteButton', () => {
	it('works its menu from the keyboard', async () => {
		vi.stubGlobal('NDEFReader', class {});
		render(NfcWriteButton, {
			tag: { protocol: 'openspool', version: '1.0', type: 'PLA' } as never,
			url: 'https://example.com/spools/1',
			spoolId: 's1'
		});
		const opener = await screen.findByRole('button', { name: /write nfc tag/i });
		await fireEvent.keyDown(opener, { key: 'ArrowDown' });
		await tick();
		const [printer, link] = screen.getAllByRole('menuitem');
		expect(document.activeElement).toBe(printer);
		await fireEvent.keyDown(printer, { key: 'ArrowDown' });
		expect(document.activeElement).toBe(link);
		await fireEvent.keyDown(link, { key: 'ArrowDown' });
		expect(document.activeElement).toBe(printer);
		await fireEvent.keyDown(printer, { key: 'End' });
		expect(document.activeElement).toBe(link);
		await fireEvent.keyDown(link, { key: 'Escape' });
		await tick();
		expect(screen.queryByRole('menu')).toBeNull();
		expect(document.activeElement).toBe(opener);
	});

	it('links the tag it writes to the spool', async () => {
		const reader = nfc();
		const spool = makeSpool({ id: 's1', tag_uids: ['04A23B'] });
		const asked = fakeServer(() => ({ status: 200, body: spool }));
		const linked = vi.fn();
		render(NfcWriteButton, {
			tag,
			url: 'https://example.com/spools/s1',
			spoolId: 's1',
			onlinked: linked
		});
		await fireEvent.click(await screen.findByRole('button', { name: /write nfc tag/i }));
		await fireEvent.click(screen.getAllByRole('menuitem')[1]);
		reader.tap('04:a2:3b');
		await waitFor(() => expect(linked).toHaveBeenCalledWith(spool));
		expect(reader.written).toHaveLength(1);
		expect(asked).toMatchObject([
			{ method: 'POST', path: '/spools/s1/tags', body: { uid: '04A23B', move: false } }
		]);
		await screen.findByText(/written as a link/i);
	});

	it('says to keep holding the tag while it writes', async () => {
		let release = () => {};
		const reader = nfc(() => new Promise<void>((r) => (release = r)));
		fakeServer(() => ({ status: 200, body: makeSpool({ id: 's1' }) }));
		render(NfcWriteButton, { tag, url: 'https://example.com/spools/s1', spoolId: 's1' });
		await fireEvent.click(await screen.findByRole('button', { name: /write nfc tag/i }));
		await fireEvent.click(screen.getAllByRole('menuitem')[1]);
		reader.tap('04:a2:3b');
		await screen.findByText(/keep holding/i);
		release();
		await screen.findByText(/written as a link/i);
	});

	it('can be stopped before a tag comes near', async () => {
		nfc();
		render(NfcWriteButton, { tag, url: 'https://example.com/spools/s1', spoolId: 's1' });
		const opener = await screen.findByRole('button', { name: /write nfc tag/i });
		await fireEvent.click(opener);
		await fireEvent.click(screen.getAllByRole('menuitem')[1]);
		expect((opener as HTMLButtonElement).disabled).toBe(true);
		await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
		await waitFor(() => expect((opener as HTMLButtonElement).disabled).toBe(false));
	});

	it('moves a tag it writes from the spool it was on', async () => {
		const reader = nfc();
		const spool = makeSpool({ id: 's1' });
		const asked = fakeServer((a) =>
			(a.body as { move: boolean }).move
				? { status: 200, body: spool }
				: {
						status: 409,
						body: {
							error: { code: 'tag_on_other_spool', message: 'That tag is on Red.' },
							spool: { id: 's2', name: 'Sunlu PLA · Red' }
						}
					}
		);
		render(NfcWriteButton, { tag, url: 'https://example.com/spools/s1', spoolId: 's1' });
		await fireEvent.click(await screen.findByRole('button', { name: /write nfc tag/i }));
		await fireEvent.click(screen.getAllByRole('menuitem')[0]);
		reader.tap('04:a2:3b');
		await screen.findByText(/no longer opens Sunlu PLA · Red/);
		expect(asked[1].body).toEqual({ uid: '04A23B', move: true });
	});
});
