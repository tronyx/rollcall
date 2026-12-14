// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CatalogEntry } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import CatalogSearch from './CatalogSearch.svelte';

afterEach(() => vi.unstubAllGlobals());

const entry = (color_name: string): CatalogEntry =>
	({
		id: 'spoolmandb:polymaker_petg',
		source: 'spoolmandb',
		brand_name: 'Polymaker',
		material_code: 'PETG',
		product_name: 'PolyLite PETG',
		color_name,
		color_hex: '#1E3A8A',
		color_hexes: ['#1E3A8A'],
		multi_color: null,
		finish: null,
		sizes: []
	}) as unknown as CatalogEntry;

describe('the catalog search', () => {
	it('lists two results that carry the same id', async () => {
		fakeServer(() => ({
			enabled: true,
			results: [entry('Galaxy Blue'), entry('Electric Blue')],
			sources: [{ source: 'spoolmandb' }]
		}));
		render(CatalogSearch, { onpick: () => {} });
		await fireEvent.input(screen.getByRole('searchbox'), { target: { value: 'polymaker petg' } });
		expect(await screen.findByText('Galaxy Blue', {}, { timeout: 2000 })).toBeTruthy();
		expect(screen.getByText('Electric Blue')).toBeTruthy();
	});

	it('marks an entry from the Rollcall Filament Database', async () => {
		fakeServer(() => ({
			enabled: true,
			results: [
				{ ...entry('Deep Blue'), id: 'rollcall:data/additions/x.json', source: 'rollcall' }
			],
			sources: [{ source: 'ofd' }, { source: 'spoolmandb' }, { source: 'rollcall' }]
		}));
		render(CatalogSearch, { onpick: () => {} });
		await fireEvent.input(screen.getByRole('searchbox'), { target: { value: 'deep blue' } });
		expect(await screen.findByText('Deep Blue', {}, { timeout: 2000 })).toBeTruthy();
		expect(screen.getByText(/· Rollcall$/)).toBeTruthy();
		expect(screen.getByRole('link', { name: 'Rollcall Filament Database' })).toBeTruthy();
	});
});
