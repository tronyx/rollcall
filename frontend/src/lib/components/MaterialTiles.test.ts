// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MaterialStock } from '#lib/api/types.ts';
import MaterialTiles from './MaterialTiles.svelte';

const of = (material: string, spools: number, g: number, shared = 0, sharedG = 0) =>
	({
		material,
		spools,
		remaining_g: g,
		shared_spools: shared,
		shared_remaining_g: sharedG
	}) satisfies MaterialStock;

const tiles = () =>
	screen
		.queryAllByRole('button', { hidden: true })
		.map((b) => b.textContent?.replace(/\s+/g, ' ').trim());
const section = (c: HTMLElement) => c.querySelector('details') as HTMLDetailsElement;

function screenWidth(wide: boolean) {
	vi.stubGlobal('matchMedia', () => ({ matches: wide }));
}

beforeEach(() => localStorage.clear());
afterEach(() => vi.unstubAllGlobals());

describe('the panels', () => {
	it('shows each material with its spools and weight, most spools first', () => {
		render(MaterialTiles, {
			stock: [of('ABS', 1, 750.5), of('PETG', 30, 28000), of('PLA', 25, 24000), of('PLA+', 1, 900)]
		});
		expect(tiles()).toEqual([
			'PETG 30 spools 28 kg left',
			'PLA 25 spools 24 kg left',
			'PLA+ 1 spool 0.9 kg left',
			'ABS 1 spool 0.75 kg left'
		]);
		expect(screen.getByText(/4 materials/)).toBeTruthy();
	});

	it('keeps shared spools out of your own numbers', () => {
		render(MaterialTiles, { stock: [of('PLA', 4, 2434.08, 1, 400.25), of('TPU', 1, 500, 1, 500)] });
		expect(tiles()).toEqual([
			'PLA 3 spools 2.03 kg left + 1 shared, 0.4 kg',
			'TPU 0 spools 0 kg left + 1 shared, 0.5 kg'
		]);
	});

	it('shows nothing when nothing is in stock', () => {
		const { container } = render(MaterialTiles, { stock: [] });
		expect(section(container)).toBeNull();
	});
});

describe('filtering', () => {
	it('adds and removes a material, and says which ones show', async () => {
		const onpick = vi.fn();
		const stock = [of('PLA', 2, 2000), of('PLA+', 1, 900)];
		const { rerender } = render(MaterialTiles, { stock, onpick });
		const plus = screen.getByRole('button', { name: /^PLA\+/ });
		expect(plus.getAttribute('aria-pressed')).toBe('false');
		await fireEvent.click(plus);
		expect(onpick).toHaveBeenLastCalledWith('PLA+');

		await rerender({ value: 'PLA+' });
		expect(plus.getAttribute('aria-pressed')).toBe('true');
		// PLA is not PLA+.
		const pla = screen.getByRole('button', { name: /^PLA 2/ });
		expect(pla.getAttribute('aria-pressed')).toBe('false');
		expect(screen.getByText(/showing PLA\+/)).toBeTruthy();
		await fireEvent.click(pla);
		expect(onpick).toHaveBeenLastCalledWith('PLA+,PLA');
		await fireEvent.click(plus);
		expect(onpick).toHaveBeenLastCalledWith(undefined);
	});
});

describe('open or closed', () => {
	const stock = [of('PLA', 2, 2000)];

	it('starts open on a wide screen and closed on a phone', () => {
		screenWidth(true);
		const wide = render(MaterialTiles, { stock });
		expect(section(wide.container).open).toBe(true);
		wide.unmount();
		screenWidth(false);
		expect(section(render(MaterialTiles, { stock }).container).open).toBe(false);
		expect(localStorage.length).toBe(0);
	});

	it('remembers what you chose', async () => {
		screenWidth(true);
		const first = render(MaterialTiles, { stock });
		section(first.container).open = false;
		await fireEvent(section(first.container), new Event('toggle'));
		first.unmount();
		expect(section(render(MaterialTiles, { stock }).container).open).toBe(false);
	});
});
