// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import NfcWriteButton from './NfcWriteButton.svelte';

afterEach(() => vi.unstubAllGlobals());

describe('NfcWriteButton', () => {
	it('works its menu from the keyboard', async () => {
		vi.stubGlobal('NDEFReader', class {});
		render(NfcWriteButton, {
			tag: { protocol: 'openspool', version: '1.0', type: 'PLA' } as never,
			url: 'https://example.com/spools/1'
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
});
