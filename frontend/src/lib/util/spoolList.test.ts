import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import {
	colorFamily,
	filtering,
	fromParams,
	joinPlaces,
	sameFilament,
	splitPlaces,
	sortSpools,
	statusChoices,
	toParams
} from './spoolList.ts';

const spool = (id: string, remaining: number, hex: string | null, updated: string) =>
	({ id, remaining_weight_g: remaining, color_hex: hex, updated_at: updated }) as Spool;

describe('dashboard address', () => {
	it('round-trips filters and sort', () => {
		const q = toParams({ q: 'bambu ', low_stock: true, brand_id: 'b1' }, 'remaining');
		expect(q).toBe('?q=bambu&brand_id=b1&low_stock=1&sort=remaining');
		expect(fromParams(new URLSearchParams(q))).toEqual({
			filter: { q: 'bambu', brand_id: 'b1', low_stock: true },
			sort: 'remaining',
			hue: ''
		});
		expect(toParams({}, 'default', 'blue')).toBe('?hue=blue');
		expect(fromParams(new URLSearchParams('hue=blue')).hue).toBe('blue');
		expect(fromParams(new URLSearchParams('hue=plaid')).hue).toBe('');
	});
	it('keeps the finish filter, and drops one it does not know', () => {
		const q = toParams({ finish: 'silk', favorite: true }, 'default');
		expect(q).toBe('?finish=silk&favorite=1');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ finish: 'silk', favorite: true });
		expect(fromParams(new URLSearchParams('finish=shiny')).filter).toEqual({});
		expect(filtering({ finish: 'matte' })).toBe(true);
	});
	it('keeps several statuses, finishes and brands, dropping unknown ones', () => {
		const q = toParams(
			{ status: 'active,drying', finish: 'silk,matte', brand_id: 'b1,b2' },
			'default'
		);
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({
			status: 'active,drying',
			finish: 'matte,silk',
			brand_id: 'b1,b2'
		});
		// Known values come back in the list's own order.
		expect(fromParams(new URLSearchParams('status=drying,lost,active')).filter).toEqual({
			status: 'active,drying'
		});
		expect(fromParams(new URLSearchParams('status=lost')).filter).toEqual({});
		expect(filtering({ status: 'sealed' })).toBe(true);
	});
	it('is empty with nothing set, and ignores unknown sorts', () => {
		expect(toParams({ include_empty: false }, 'default')).toBe('');
		expect(fromParams(new URLSearchParams('sort=nope')).sort).toBe('default');
	});
	it('keeps the printers of the Location filter apart from its locations', () => {
		const places = { location_id: 'l1,l2', printer_id: 'p1' };
		expect(joinPlaces(places)).toBe('l1,l2,printer:p1');
		expect(splitPlaces('l1,printer:p1,l2')).toEqual(places);
		expect(splitPlaces('printer:p1')).toEqual({ location_id: undefined, printer_id: 'p1' });
		expect(splitPlaces(undefined)).toEqual({ location_id: undefined, printer_id: undefined });
		expect(joinPlaces({})).toBeUndefined();
		const q = toParams({ printer_id: 'p1' }, 'default');
		expect(q).toBe('?printer_id=p1');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ printer_id: 'p1' });
		expect(filtering({ printer_id: 'p1' })).toBe(true);
	});
	it('keeps None in the Location filter beside its locations and printers', () => {
		const places = { location_id: 'l1', printer_id: 'p1', no_location: true };
		expect(joinPlaces(places)).toBe('none,l1,printer:p1');
		expect(splitPlaces('l1,none,printer:p1')).toEqual(places);
		expect(splitPlaces('none')).toEqual({
			location_id: undefined,
			printer_id: undefined,
			no_location: true
		});
		expect(splitPlaces('l1').no_location).toBeUndefined();
		const q = toParams({ no_location: true }, 'default');
		expect(q).toBe('?no_location=1');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ no_location: true });
		expect(filtering({ no_location: true })).toBe(true);
	});
	it('keeps exact materials in the address, apart from the families', () => {
		const q = toParams({ material: 'PLA+,PETG' }, 'default');
		expect(q).toBe('?material=PLA%2B%2CPETG');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ material: 'PLA+,PETG' });
		expect(filtering({ material: 'PLA' })).toBe(true);
	});
	it('keeps the spools without a price in the address', () => {
		const q = toParams({ no_price: true }, 'default');
		expect(q).toBe('?no_price=1');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ no_price: true });
		expect(filtering({ no_price: true })).toBe(true);
	});
	it('keeps the spools not checked in the address', () => {
		const q = toParams({ not_checked: true }, 'default');
		expect(q).toBe('?not_checked=1');
		expect(fromParams(new URLSearchParams(q)).filter).toEqual({ not_checked: true });
		expect(filtering({ not_checked: true })).toBe(true);
	});
	it('counts the low stock tile as a filter, but not showing empty spools', () => {
		expect(filtering({ low_stock: true })).toBe(true);
		expect(filtering({ include_empty: true, q: '  ' })).toBe(false);
	});
});

describe('sorting', () => {
	const list = [
		spool('a', 500, '#0000FF', '2026-11-01'),
		spool('b', 20, '#808080', '2026-11-03'),
		spool('c', 900, '#FF0000', '2026-11-02')
	];
	it('puts the least left first', () => {
		expect(sortSpools(list, 'remaining').map((s) => s.id)).toEqual(['b', 'a', 'c']);
	});
	it('puts the latest change first', () => {
		expect(sortSpools(list, 'recent').map((s) => s.id)).toEqual(['b', 'c', 'a']);
	});
	it('orders by hue with greys last', () => {
		expect(sortSpools(list, 'color').map((s) => s.id)).toEqual(['c', 'a', 'b']);
	});
	it('leaves the server order alone by default', () => {
		expect(sortSpools(list, 'default')).toBe(list);
	});
});

describe('color families', () => {
	it('sorts common filament colors into chips', () => {
		expect(colorFamily('#000000')).toBe('black');
		expect(colorFamily('#FFFFFF')).toBe('white');
		expect(colorFamily('#F5F5F0')).toBe('white');
		expect(colorFamily('#808080')).toBe('grey');
		expect(colorFamily('#FF0000')).toBe('red');
		expect(colorFamily('#FF8000')).toBe('orange');
		expect(colorFamily('#8B4513')).toBe('brown');
		expect(colorFamily('#FFE000')).toBe('yellow');
		expect(colorFamily('#00AE42')).toBe('green');
		expect(colorFamily('#0A2CA5')).toBe('blue');
		expect(colorFamily('#7B2FBE')).toBe('purple');
		expect(colorFamily('#F55A9A')).toBe('pink');
		expect(colorFamily(null)).toBeNull();
	});
});

describe('a filament you already have', () => {
	const have = (id: string, over: Partial<Spool> = {}) =>
		({
			id,
			access: 'owner',
			brand_name: 'Polymaker',
			material_code: 'PLA',
			product_name: 'PolyTerra',
			color_name: 'Charcoal Black',
			created_at: `2026-01-0${id}T00:00:00Z`,
			...over
		}) as Spool;
	const typed = { brand_name: ' polymaker', material_code: 'PLA', color_name: 'charcoal black ' };

	it('matches brand, material and color whatever the case, newest first', () => {
		const found = sameFilament([have('1'), have('3'), have('2', { color_name: 'Red' })], typed);
		expect(found.map((s) => s.id)).toEqual(['3', '1']);
	});
	it('minds the product line only when one is typed', () => {
		const spools = [have('1'), have('2', { product_name: 'PolyLite' })];
		expect(sameFilament(spools, typed)).toHaveLength(2);
		expect(sameFilament(spools, { ...typed, product_name: 'polylite' }).map((s) => s.id)).toEqual([
			'2'
		]);
	});
	it('leaves out other materials, shared spools and half-typed filaments', () => {
		expect(sameFilament([have('1', { material_code: 'PETG' })], typed)).toEqual([]);
		expect(sameFilament([have('1', { access: 'edit' })], typed)).toEqual([]);
		expect(sameFilament([have('1')], { ...typed, color_name: ' ' })).toEqual([]);
	});
});

describe('statusChoices', () => {
	it("doesn't offer Drying for a used-up or archived spool", () => {
		const values = (current: string) => statusChoices(current).map((s) => s.value);
		expect(values('active')).toContain('drying');
		expect(values('sealed')).toContain('drying');
		expect(values('empty')).not.toContain('drying');
		expect(values('archived')).toEqual(['sealed', 'active', 'empty', 'archived']);
	});
});
