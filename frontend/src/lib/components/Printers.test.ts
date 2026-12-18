// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Dryer, Printer } from '#lib/api/types.ts';
import Dryers from './Dryers.svelte';
import Printers from './Printers.svelte';

const printer = {
	id: 'p1',
	name: 'X1C',
	model: 'Bambu Lab P2S',
	nozzle_diameter_mm: 0.4
} as Printer;
const dryer = {
	id: 'd1',
	name: 'Dry',
	model: 'Sunlu S1 Plus',
	slots: 1,
	drying: []
} as unknown as Dryer;

describe('Printers pictures', () => {
	it('shows a picture on the printer card', () => {
		render(Printers, { printers: [printer] });
		expect(screen.getByRole('img', { name: 'Drawing of Bambu Lab P2S' })).toBeTruthy();
	});

	it('shows your own picture on the card in place of the drawing', () => {
		render(Printers, { printers: [{ ...printer, photo_url: '/api/photos/ph/file' }] });
		const img = screen.getByRole('img', { name: 'Picture of X1C' });
		expect(img.getAttribute('src')).toBe('/api/photos/ph/file');
		expect(screen.queryByRole('img', { name: /Drawing of/ })).toBeNull();
	});

	it('has the picture controls in the edit form', async () => {
		render(Printers, { printers: [printer] });
		(await screen.findByRole('button', { name: 'Edit X1C' })).click();
		expect(await screen.findByLabelText('Upload')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'From a link' })).toBeTruthy();
	});

	it('offers known models in the Model field', async () => {
		const { container } = render(Printers, { printers: [] });
		(await screen.findByRole('button', { name: '+ Add printer' })).click();
		const input = await screen.findByLabelText('Model');
		const list = container.querySelector(`datalist#${input.getAttribute('list')}`);
		const values = [...list!.querySelectorAll('option')].map((o) => o.getAttribute('value'));
		expect(values).toContain('Bambu Lab P2S');
	});
});

describe('Dryers pictures', () => {
	it('shows a picture on the card and in the selected dryer panel', () => {
		render(Dryers, { dryers: [dryer], selected: 'd1', spools: [] });
		expect(screen.getAllByRole('img', { name: /Drawing of Sunlu/ }).length).toBe(2);
	});

	it('shows your own picture on the card and in the panel', () => {
		render(Dryers, {
			dryers: [{ ...dryer, photo_url: '/api/photos/dp/file' }],
			selected: 'd1',
			spools: []
		});
		expect(screen.getAllByRole('img', { name: 'Picture of Dry' }).length).toBe(2);
	});

	it('offers dryer models in the Model field', async () => {
		const { container } = render(Dryers, { dryers: [], spools: [] });
		(await screen.findByRole('button', { name: '+ Add dryer' })).click();
		const input = await screen.findByLabelText('Model');
		const list = container.querySelector(`datalist#${input.getAttribute('list')}`);
		const values = [...list!.querySelectorAll('option')].map((o) => o.getAttribute('value'));
		expect(values).toContain('Sunlu S1 Plus');
	});
});
