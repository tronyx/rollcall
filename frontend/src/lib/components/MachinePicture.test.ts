// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import MachinePicture from './MachinePicture.svelte';

describe('MachinePicture', () => {
	it('draws a known model', async () => {
		render(MachinePicture, { kind: 'printer', model: 'Bambu Lab P2S' });
		const pic = await screen.findByRole('img', { name: 'Drawing of Bambu Lab P2S' });
		await waitFor(() => expect(pic.querySelector('svg')).not.toBeNull());
	});

	it('shows the photo when there is a photoUrl', () => {
		render(MachinePicture, {
			kind: 'printer',
			model: 'Bambu Lab P2S',
			photoUrl: '/api/printers/1/picture',
			name: 'X1C'
		});
		const img = screen.getByRole('img', { name: 'Picture of X1C' });
		expect(img.tagName).toBe('IMG');
		expect(img.getAttribute('src')).toBe('/api/printers/1/picture');
		expect(screen.queryByRole('img', { name: /Drawing of/ })).toBeNull();
	});

	it("shows the maker's photo of a model when asked, and the drawing otherwise", async () => {
		render(MachinePicture, { kind: 'printer', model: 'Bambu Lab H3C', maker: true });
		const img = screen.getByRole('img', { name: 'Photo of Bambu Lab H3C' });
		expect(img.tagName).toBe('IMG');
		expect(img.getAttribute('src')).toMatch(/bambu-lab-h3c.*\.webp/);
	});

	it('keeps the drawing for a model with no photo, even when asked', async () => {
		render(MachinePicture, { kind: 'printer', model: 'Bambu Lab P1P', maker: true });
		const pic = await screen.findByRole('img', { name: 'Drawing of Bambu Lab P1P' });
		await waitFor(() => expect(pic.querySelector('svg')).not.toBeNull());
	});

	it("puts an attached photo before the maker's", () => {
		render(MachinePicture, {
			kind: 'printer',
			model: 'Bambu Lab H3C',
			photoUrl: '/api/photos/1/file',
			name: 'Shop H3C',
			maker: true
		});
		expect(screen.getByRole('img', { name: 'Picture of Shop H3C' })).toBeTruthy();
		expect(screen.queryByRole('img', { name: /Photo of/ })).toBeNull();
	});

	it('falls back to a drawing for an unknown model', async () => {
		render(MachinePicture, { kind: 'dryer', model: 'Nothing Like It' });
		const pic = await screen.findByRole('img', { name: 'Drawing of Nothing Like It' });
		await waitFor(() => expect(pic.querySelector('svg')).not.toBeNull());
	});

	it('draws a generic one with no model', async () => {
		render(MachinePicture, { kind: 'printer', model: null });
		const pic = await screen.findByRole('img', { name: 'Drawing of a printer' });
		await waitFor(() => expect(pic.querySelector('svg')).not.toBeNull());
	});

	it('hides a decorative drawing or photo from screen readers', async () => {
		const { container } = render(MachinePicture, {
			kind: 'printer',
			model: 'Bambu Lab P2S',
			decorative: true
		});
		await waitFor(() => expect(container.querySelector('svg')).not.toBeNull());
		expect(screen.queryByRole('img')).toBeNull();
		expect(container.firstElementChild?.getAttribute('aria-hidden')).toBe('true');
	});

	it('gives a decorative photo an empty description', () => {
		const { container } = render(MachinePicture, {
			kind: 'printer',
			photoUrl: '/api/photos/1/file',
			name: 'X1C',
			decorative: true
		});
		expect(container.querySelector('img')?.getAttribute('alt')).toBe('');
	});

	it('takes its size from classes when given them, so it can grow with its card', async () => {
		const { container } = render(MachinePicture, {
			kind: 'printer',
			model: 'Bambu Lab P2S',
			sizeClass: 'size-20 @sm:size-28',
			decorative: true
		});
		const box = container.firstElementChild as HTMLElement;
		expect(box.className).toContain('@sm:size-28');
		expect(box.getAttribute('style')).toBeNull();
	});
});
