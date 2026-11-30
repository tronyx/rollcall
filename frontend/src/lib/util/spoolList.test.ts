import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import { filtering, fromParams, sortSpools, toParams } from './spoolList.ts';

const spool = (id: string, remaining: number, hex: string | null, updated: string) =>
	({ id, remaining_weight_g: remaining, color_hex: hex, updated_at: updated }) as Spool;

describe('dashboard address', () => {
	it('round-trips filters and sort', () => {
		const q = toParams({ q: 'bambu ', low_stock: true, brand_id: 'b1' }, 'remaining');
		expect(q).toBe('?q=bambu&brand_id=b1&low_stock=1&sort=remaining');
		expect(fromParams(new URLSearchParams(q))).toEqual({
			filter: { q: 'bambu', brand_id: 'b1', low_stock: true },
			sort: 'remaining'
		});
	});
	it('is empty with nothing set, and ignores unknown sorts', () => {
		expect(toParams({ include_empty: false }, 'default')).toBe('');
		expect(fromParams(new URLSearchParams('sort=nope')).sort).toBe('default');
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
