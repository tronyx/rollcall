// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { goto } from '$app/navigation';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import NfcScanButton from './NfcScanButton.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/paths', () => ({
	asset: (p: string) => p,
	resolve: (p: string, params: Record<string, string> = {}) => p.replace('[id]', params.id ?? '')
}));

afterEach(() => {
	vi.unstubAllGlobals();
	vi.mocked(goto).mockClear();
});

/** Web NFC with one reader a test can tap a blank tag on. */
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
		tap: (serialNumber: string, records: unknown[] = []) =>
			on.reading?.forEach((fn) => fn({ serialNumber, message: { records } }))
	};
}

// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};

/** What another app's OpenSpool tag holds. */
const foreignRecord = {
	recordType: 'mime',
	mediaType: 'application/json',
	data: new DataView(
		new TextEncoder().encode(
			JSON.stringify({ protocol: 'openspool', type: 'PLA', color_hex: 'FFAABB', brand: 'Sunlu' })
		).buffer
	)
};

describe('scanning a tag', () => {
	it('opens the spool a tag is linked to by its serial number', async () => {
		const tag = nfc();
		const spool = makeSpool();
		const asked = fakeServer(() => ({ status: 200, body: spool }));
		render(NfcScanButton);
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		tag.tap('04:a2:3b');
		await waitFor(() => expect(goto).toHaveBeenCalledWith(`/spools/${spool.id}`));
		expect(asked[0].path).toBe('/spools/by-tag/04A23B');
	});

	it('looks a tag up once while it is held there', async () => {
		const tag = nfc();
		const spool = makeSpool();
		let answer = (_: unknown) => {};
		const asked = fakeServer(() => new Promise((r) => (answer = r)));
		render(NfcScanButton);
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		// A phone reads a tag held still again and again.
		tag.tap('04:a2:3b');
		tag.tap('04:a2:3b');
		await waitFor(() => expect(asked).toHaveLength(1));
		answer({ status: 200, body: spool });
		await waitFor(() => expect(goto).toHaveBeenCalledTimes(1));
		tag.tap('04:a2:3b');
		await new Promise((r) => setTimeout(r, 20));
		expect(asked).toHaveLength(1);
	});

	it('keeps scanning after a tag linked to nothing', async () => {
		const tag = nfc();
		const spool = makeSpool();
		fakeServer((a) =>
			a.path.endsWith('/AABB')
				? { status: 200, body: spool }
				: refusal(404, 'not_found', 'spool not found')
		);
		render(NfcScanButton);
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		tag.tap('04:a2:3b');
		await screen.findByText(/doesn’t open a spool|doesn't open a spool/);
		tag.tap('aa:bb');
		await waitFor(() => expect(goto).toHaveBeenCalledWith(`/spools/${spool.id}`));
	});

	it('opens a linked OpenSpool tag from another app, and offers its spools when not linked', async () => {
		const tag = nfc();
		const spool = makeSpool();
		const asked = fakeServer((a) =>
			a.path === '/spools/by-tag/0102'
				? { status: 200, body: spool }
				: a.path.startsWith('/spools/by-tag/')
					? refusal(404, 'not_found', 'spool not found')
					: []
		);
		render(NfcScanButton);
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		tag.tap('04:a2:3b', [foreignRecord]);
		await screen.findByText(/doesn’t say which spool|doesn't say which spool/);
		expect(asked[0].path).toBe('/spools/by-tag/04A23B');
		expect(goto).not.toHaveBeenCalled();
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		tag.tap('01:02', [foreignRecord]);
		await waitFor(() => expect(goto).toHaveBeenCalledWith(`/spools/${spool.id}`));
	});

	it('says so when the tag is linked to nothing', async () => {
		const tag = nfc();
		fakeServer(() => refusal(404, 'not_found', 'spool not found'));
		render(NfcScanButton);
		await fireEvent.click(await screen.findByRole('button', { name: /scan tag/i }));
		tag.tap('04:a2:3b');
		await screen.findByText(/doesn’t open a spool|doesn't open a spool/);
		expect(goto).not.toHaveBeenCalled();
	});
});
