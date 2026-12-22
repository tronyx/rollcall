// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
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
});
