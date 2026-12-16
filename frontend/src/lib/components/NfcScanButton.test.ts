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
		tap: (serialNumber: string) =>
			on.reading?.forEach((fn) => fn({ serialNumber, message: { records: [] } }))
	};
}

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
