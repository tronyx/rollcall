// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
const nav = vi.hoisted(() => ({ replaceState: vi.fn() }));
vi.mock('$app/navigation', () => ({ replaceState: nav.replaceState, goto: vi.fn() }));
// Opened from an address that asks for the prints on no printer.
vi.mock('$app/state', () => ({
	page: { url: new URL('http://rollcall.test/prints?printer=none'), state: {} }
}));

const { default: Page } = await import('./+page.svelte');

describe('the prints page', () => {
	it('filters by printer from the address, and keeps a new pick in it', async () => {
		const asked = fakeServer((a) =>
			a.path.startsWith('/printers?') || a.path === '/printers' ? [{ id: 'p1', name: 'X1C' }] : []
		);
		render(Page);
		await waitFor(() =>
			expect(asked.map((a) => a.path)).toContain('/prints?no_printer=true&limit=50')
		);

		const picker = await screen.findByRole('button', { name: 'Printer: No printer' });
		await fireEvent.click(picker);
		await fireEvent.click(screen.getByRole('checkbox', { name: 'X1C' }));

		expect(nav.replaceState).toHaveBeenLastCalledWith('/prints?printer=none%2Cp1', {});
		await waitFor(() =>
			expect(asked.map((a) => a.path)).toContain('/prints?printer_id=p1&no_printer=true&limit=50')
		);
		expect(screen.getByRole('button', { name: 'Printer: No printer, X1C' })).toBeTruthy();
	});
});
