// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import MachinePicture from './MachinePicture.svelte';

describe('MachinePicture', () => {
	it('draws a known model', () => {
		render(MachinePicture, { kind: 'printer', model: 'Bambu Lab P2S' });
		const pic = screen.getByRole('img', { name: 'Drawing of Bambu Lab P2S' });
		expect(pic.querySelector('svg')).not.toBeNull();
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

	it('falls back to a drawing for an unknown model', () => {
		render(MachinePicture, { kind: 'dryer', model: 'Nothing Like It' });
		const pic = screen.getByRole('img', { name: 'Drawing of Nothing Like It' });
		expect(pic.querySelector('svg')).not.toBeNull();
	});

	it('draws a generic one with no model', () => {
		render(MachinePicture, { kind: 'printer', model: null });
		const pic = screen.getByRole('img', { name: 'Drawing of a printer' });
		expect(pic.querySelector('svg')).not.toBeNull();
	});
});
