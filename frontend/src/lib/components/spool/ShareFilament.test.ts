// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CatalogEntry, Filament } from '#lib/api/types.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { fakeServer } from '#lib/testing/server.ts';
import ShareFilament from './ShareFilament.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
	prefs.shareFilaments = true;
});

const filament = {
	id: 'f1',
	brand_name: 'Sunlu',
	material_code: 'PLA',
	product_name: 'PLA Matte',
	color_name: 'Black',
	color_hex: '#1B1B1B',
	color_hexes: ['#1B1B1B'],
	multi_color: null,
	finish: 'matte',
	diameter_mm: 1.75,
	nominal_weight_g: 1000,
	typical_tare_g: null,
	nozzle_temp_min_c: 200,
	nozzle_temp_max_c: 230,
	spec_source: 'manual',
	source_url: null
} as unknown as Filament;

const entry = (over: Partial<CatalogEntry> = {}) =>
	({
		id: 'ofd-black',
		source: 'ofd',
		brand_name: 'Sunlu',
		material_code: 'PLA',
		product_name: 'PLA Matte',
		color_name: 'Black',
		color_hex: '#1B1B1B',
		color_hexes: ['#1B1B1B'],
		multi_color: null,
		finish: 'matte',
		nozzle_temp_min_c: 200,
		nozzle_temp_max_c: 230,
		sizes: [],
		...over
	}) as unknown as CatalogEntry;

const SHARE = 'https://github.com/tronyx/rollcalldb';

function catalog(results: CatalogEntry[], share_url: string | null = SHARE) {
	// A body with `status` would read as a whole reply: it goes in `body`.
	return fakeServer(() => ({
		status: 200,
		body: { enabled: true, results, sources: [], status: null, share_url }
	}));
}

describe('sharing a filament', () => {
	it('offers to share a filament the catalog lacks', async () => {
		const asked = catalog([entry({ color_name: 'White' })]);
		render(ShareFilament, { filament });
		const link = await screen.findByRole('link', { name: 'Share this filament' });
		expect(link.getAttribute('href')).toMatch(
			/^https:\/\/github\.com\/tronyx\/rollcalldb\/issues\/new\?template=add-filament\.yml&/
		);
		expect(link.getAttribute('target')).toBe('_blank');
		expect(link.getAttribute('rel')).toContain('noopener');
		expect(screen.getByText(/Nothing is sent until you submit it/)).toBeTruthy();
		expect(asked[0].path).toMatch(/^\/catalog\?q=Sunlu(\+|%20)PLA(\+|%20)Black/);
	});

	it('offers a correction when the catalog has it with other values', async () => {
		catalog([entry({ nozzle_temp_min_c: 190 })]);
		render(ShareFilament, { filament });
		const link = await screen.findByRole('link', { name: 'Suggest a correction' });
		expect(link.getAttribute('href')).toMatch(/template=correct-filament\.yml/);
		expect(link.getAttribute('href')).toMatch(/upstream_id=ofd-black/);
		expect(link.getAttribute('target')).toBe('_blank');
		expect(link.getAttribute('rel')).toContain('noopener');
		expect(screen.queryByRole('link', { name: 'Share this filament' })).toBeNull();
	});

	it('offers nothing when the catalog has it the same', async () => {
		const asked = catalog([entry()]);
		const { container } = render(ShareFilament, { filament });
		await vi.waitFor(() => expect(asked.length).toBe(1));
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('link')).toBeNull();
		expect(container.textContent?.trim()).toBe('');
	});

	it('offers nothing when the setting is off', async () => {
		prefs.shareFilaments = false;
		const asked = catalog([]);
		render(ShareFilament, { filament });
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('link')).toBeNull();
		expect(asked.length).toBe(0);
	});

	it('offers nothing when the server has sharing turned off', async () => {
		const asked = catalog([], null);
		render(ShareFilament, { filament });
		await vi.waitFor(() => expect(asked.length).toBe(1));
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('link')).toBeNull();
	});
});
