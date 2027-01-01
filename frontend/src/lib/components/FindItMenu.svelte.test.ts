// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import FindItMenu from './FindItMenu.svelte';
import SlicerMenu from './SlicerMenu.svelte';
import type { ModelFile } from '#lib/api/types.ts';

// Both are a button that shows a list of links or buttons: a disclosure,
// not a menu, so Escape gives the focus back to the button.
describe('the Find it and slicer dropdowns', () => {
	it('Find it: Escape from a link closes the list and focuses the button', async () => {
		render(FindItMenu, { what: { terms: 'Bambu Lab PLA Basic Jade White' } });
		const button = screen.getByRole('button', { name: 'Find it' });
		expect(button.hasAttribute('aria-haspopup')).toBe(false);
		await fireEvent.click(button);
		expect(button.getAttribute('aria-expanded')).toBe('true');
		const link = screen.getAllByRole('link')[0];
		link.focus();
		await fireEvent.keyDown(link, { key: 'Escape' });
		expect(button.getAttribute('aria-expanded')).toBe('false');
		expect(document.activeElement).toBe(button);
	});

	it('Find it: Escape with the focus elsewhere closes it and leaves the focus', async () => {
		render(FindItMenu, { what: { terms: 'PLA' } });
		const outside = document.createElement('input');
		document.body.append(outside);
		const button = screen.getByRole('button', { name: 'Find it' });
		await fireEvent.click(button);
		outside.focus();
		await fireEvent.keyDown(outside, { key: 'Escape' });
		expect(button.getAttribute('aria-expanded')).toBe('false');
		expect(document.activeElement).toBe(outside);
		outside.remove();
	});

	it("Find it: asks once for the maker's page, and lists it", async () => {
		const url = 'https://acme.test/products/pla?variant=1';
		const asked = fakeServer(() => ({ page: { url, this_color: true } }));
		render(FindItMenu, { what: { terms: 'Acme PLA Red' }, filamentId: 'f1' });
		expect(asked).toEqual([]);
		const button = screen.getByRole('button', { name: 'Find it' });
		await fireEvent.pointerEnter(button);
		await fireEvent.focus(button);
		await fireEvent.click(button);
		const link = await screen.findByRole('link', { name: /Maker's page/ });
		expect(link.getAttribute('href')).toBe(url);
		expect(link.textContent).toContain('this color');
		expect(asked.map((a) => a.path)).toEqual(['/filaments/f1/maker-page']);
	});

	it("Find it: works without the maker's page, and asks again next time", async () => {
		const asked = fakeServer(() => refusal(500, 'internal', 'No'));
		render(FindItMenu, { what: { terms: 'Acme PLA Red' }, filamentId: 'f1' });
		const button = screen.getByRole('button', { name: 'Find it' });
		await fireEvent.click(button);
		expect(screen.getByRole('link', { name: /Amazon/ })).toBeTruthy();
		await waitFor(() => expect(asked.length).toBe(1));
		await new Promise((done) => setTimeout(done));
		await fireEvent.click(button);
		await waitFor(() => expect(asked.length).toBe(2));
		expect(screen.queryByRole('link', { name: /Maker's page/ })).toBeNull();
	});

	it('Slicer: Escape from a slicer closes the list and focuses the arrow', async () => {
		const file = { id: 'f1', url: '/api/model-files/f1' } as unknown as ModelFile;
		render(SlicerMenu, { file, onerror: () => {} });
		const arrow = screen.getByRole('button', { name: 'Other slicers' });
		expect(arrow.hasAttribute('aria-haspopup')).toBe(false);
		await fireEvent.click(arrow);
		const item = screen.getAllByRole('listitem')[0].querySelector('button')!;
		item.focus();
		await fireEvent.keyDown(item, { key: 'Escape' });
		expect(arrow.getAttribute('aria-expanded')).toBe('false');
		expect(document.activeElement).toBe(arrow);
	});

	it('Find it: choosing a shop closes the list and focuses the button', async () => {
		render(FindItMenu, { what: { terms: 'PLA' } });
		const button = screen.getByRole('button', { name: 'Find it' });
		await fireEvent.click(button);
		const link = screen.getAllByRole('link')[0];
		link.focus();
		// The new tab itself isn't for a test to open.
		link.addEventListener('click', (e) => e.preventDefault());
		await fireEvent.click(link);
		expect(button.getAttribute('aria-expanded')).toBe('false');
		expect(document.activeElement).toBe(button);
	});

	it('Slicer: choosing one gives the focus to the button once it is done', async () => {
		fakeServer(() => refusal(500, 'internal', 'No link'));
		const file = { id: 'f1', url: '/api/model-files/f1' } as unknown as ModelFile;
		let said: string | null = null;
		render(SlicerMenu, { file, onerror: (m: string | null) => (said = m ?? said) });
		await fireEvent.click(screen.getByRole('button', { name: 'Other slicers' }));
		const item = screen.getByRole('button', { name: /^Open in OrcaSlicer/ });
		item.focus();
		await fireEvent.click(item);
		const main = await screen.findByRole('button', { name: /^Open in (?!…)/ });
		await waitFor(() => expect(document.activeElement).toBe(main));
		expect(main.hasAttribute('disabled')).toBe(false);
		expect(said).not.toBeNull();
	});
});
