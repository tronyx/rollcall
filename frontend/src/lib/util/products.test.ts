import { describe, expect, it } from 'vitest';
import type { Product } from '#lib/api/types.ts';
import {
	blankProduct,
	printedAs,
	priceRange,
	productBody,
	productMatches,
	productProblem,
	toProductDraft
} from './products.ts';

const option = (over: Record<string, unknown> = {}) => ({
	id: 'o1',
	name: 'Blue',
	sku: 'DRG-1',
	filament_id: 'f1',
	filament_name: 'Elegoo PLA Blue',
	color_hex: '#0000FF',
	price: 12.5,
	quantity_prices: [{ from: 10, price: 10 }],
	...over
});
const product = (over: Record<string, unknown> = {}) =>
	({
		id: 'p1',
		name: 'Dragon',
		model_id: 'm1',
		model_name: 'Articulated dragon',
		plates: 1,
		pieces_per_plate: 6,
		currency: 'USD',
		notes: null,
		archived_at: null,
		created_at: '2026-12-01T10:00:00Z',
		updated_at: '2026-12-01T10:00:00Z',
		version: 3,
		options: [option()],
		...over
	}) as Product;

describe('products', () => {
	it('shows one price, or the range of its options', () => {
		expect(priceRange(product())).toBe('$12.50');
		expect(
			priceRange(product({ options: [option({ price: 18 }), option({ id: 'o2', price: 9 })] }))
		).toBe('$9.00 – $18.00');
	});

	it('says how it is printed, when that is worth saying', () => {
		expect(printedAs(product())).toBe('6 per plate');
		expect(printedAs(product({ pieces_per_plate: 1, plates: 3 }))).toBe('3 plates each');
		expect(printedAs(product({ pieces_per_plate: 1 }))).toBe('');
	});

	it('is found by its name, model, options, SKUs and filaments', () => {
		for (const q of ['drag', 'drg-1', 'blue dragon', 'elegoo', 'articulated', ''])
			expect(productMatches(product(), q), q).toBe(true);
		expect(productMatches(product(), 'dragon red')).toBe(false);
	});

	it('goes to the form and back unchanged', () => {
		const p = product();
		expect(productBody(toProductDraft(p))).toEqual({
			name: 'Dragon',
			model_id: 'm1',
			plates: 1,
			pieces_per_plate: 6,
			currency: 'USD',
			notes: null,
			version: 3,
			options: [
				{
					id: 'o1',
					name: 'Blue',
					sku: 'DRG-1',
					filament_id: 'f1',
					price: 12.5,
					quantity_prices: [{ from: 10, price: 10 }]
				}
			]
		});
	});

	it('says what is still needed before it is saved', () => {
		const d = blankProduct('USD');
		expect(productProblem(d)).toMatch(/name/);
		d.name = 'Dragon';
		expect(productProblem(d)).toMatch(/price/);
		d.options[0].price = 5;
		expect(productProblem(d)).toBeNull();
		d.options.push({ ...d.options[0], quantity_prices: [] });
		expect(productProblem(d)).toMatch(/name/);
		d.options[0].name = 'Red';
		d.options[1].name = 'red ';
		expect(productProblem(d)).toMatch(/both called/);
		d.options[1].name = 'Blue';
		d.options[0].quantity_prices = [
			{ from: 5, price: 4 },
			{ from: 5, price: 3 }
		];
		expect(productProblem(d)).toMatch(/twice/);
		d.options[0].quantity_prices = [{ from: 1, price: 4 }];
		expect(productProblem(d)).toMatch(/2 or more/);
	});
});
