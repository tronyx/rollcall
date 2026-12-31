import { describe, expect, it } from 'vitest';
import type { NewOrderLine, Product } from '#lib/api/types.ts';
import {
	blankProduct,
	fillItem,
	itemName,
	printedAs,
	priceAt,
	priceRange,
	productChoices,
	productFromItem,
	productFromSearch,
	productSearch,
	quantityChanged,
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
	stock: 0,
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
		packaging: 0.75,
		labor_minutes: 2.5,
		weight_oz: 6.25,
		notes: null,
		archived_at: null,
		created_at: '2026-12-01T10:00:00Z',
		updated_at: '2026-12-01T10:00:00Z',
		order_count: 0,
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
			packaging: 0.75,
			labor_minutes: 2.5,
			weight_oz: 6.25,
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

	const blank = (over: Partial<NewOrderLine> = {}): NewOrderLine => ({
		id: null,
		description: '',
		quantity: 1,
		plates: 1,
		unit_price: 0,
		...over
	});
	const two = product({
		plates: 2,
		pieces_per_plate: 1,
		options: [
			option(),
			option({
				id: 'o2',
				name: 'Red',
				sku: null,
				filament_id: 'f2',
				price: 14,
				quantity_prices: []
			})
		]
	});
	const [blue, red] = productChoices([two]);

	it('has the price for how many', () => {
		const o = option({
			quantity_prices: [
				{ from: 10, price: 10 },
				{ from: 50, price: 8 }
			]
		});
		expect([1, 9, 10, 49, 50, 500].map((n) => priceAt(o, n))).toEqual([12.5, 12.5, 10, 10, 8, 8]);
		expect(priceAt(o, null)).toBe(12.5);
	});

	it('offers each option, and names an item after it', () => {
		expect(productChoices([product(), product({ archived_at: '2026-12-02' })])).toHaveLength(1);
		expect(itemName(blue)).toBe('Dragon, Blue');
		expect(itemName(productChoices([product({ options: [option({ name: null })] })])[0])).toBe(
			'Dragon'
		);
		// An archived one is still named on an item that has it.
		expect(productChoices([product({ archived_at: '2026-12-02' })], new Set(['o1']))).toHaveLength(
			1
		);
	});

	it('fills in a blank item, at the price for its quantity', () => {
		const item = blank({ quantity: 12 });
		fillItem(item, blue, null, 'USD');
		expect(item).toMatchObject({
			product_option_id: 'o1',
			description: 'Dragon, Blue',
			sku: 'DRG-1',
			model_id: 'm1',
			filament_id: 'f1',
			plates: 2,
			unit_price: 10
		});
		// Changed to the other option, what came from the first one goes.
		fillItem(item, red, blue, 'USD');
		expect(item).toMatchObject({
			product_option_id: 'o2',
			description: 'Dragon, Red',
			sku: '',
			filament_id: 'f2',
			unit_price: 14
		});
	});

	it('leaves a name and price of the order alone', () => {
		const item = blank({ description: 'Etsy dragon', unit_price: 20 });
		fillItem(item, blue, null, 'USD');
		expect(item.description).toBe('Etsy dragon');
		expect(item.unit_price).toBe(20);
		expect(item.sku).toBe('DRG-1');
	});

	it('fills in no price from another currency', () => {
		const item = blank();
		fillItem(item, blue, null, 'EUR');
		expect(item.unit_price).toBe(0);
		expect(item.description).toBe('Dragon, Blue');
	});

	it('follows the quantity until a price is typed', () => {
		const item = blank();
		fillItem(item, blue, null, 'USD');
		quantityChanged(item, 10, blue, 'USD');
		expect(item).toMatchObject({ quantity: 10, unit_price: 10 });
		quantityChanged(item, 3, blue, 'USD');
		expect(item.unit_price).toBe(12.5);
		item.unit_price = 11;
		quantityChanged(item, 10, blue, 'USD');
		expect(item).toMatchObject({ quantity: 10, unit_price: 11 });
	});

	it('is made from an item, at its price', () => {
		const item = blank({
			description: ' Dragon ',
			sku: 'DRG-1',
			model_id: 'm1',
			filament_id: 'f1',
			plates: 2,
			quantity: 3,
			unit_price: 12.5
		});
		expect(productFromItem(item, 'EUR')).toMatchObject({
			name: 'Dragon',
			model_id: 'm1',
			plates: 2,
			pieces_per_plate: 1,
			currency: 'EUR',
			options: [{ id: null, name: '', sku: 'DRG-1', filament_id: 'f1', price: 12.5 }]
		});
		// A long title, such as Etsy's, is cut to what a product's name can be.
		expect(productFromItem(blank({ description: 'x'.repeat(300) }), 'USD').name).toHaveLength(200);
	});

	it('goes from the calculator to the form in the address', () => {
		const search = productSearch({
			name: 'Dragon & egg',
			model_id: 'm1',
			filament_id: 'f1',
			plates: 1,
			pieces_per_plate: 6,
			price: 4.5,
			minutes: 3.33
		});
		expect(productFromSearch(search, 'USD')).toMatchObject({
			name: 'Dragon & egg',
			model_id: 'm1',
			plates: 1,
			pieces_per_plate: 6,
			currency: 'USD',
			labor_minutes: 3.33,
			weight_oz: null,
			options: [{ filament_id: 'f1', price: 4.5 }]
		});
		expect(productFromSearch('', 'USD')).toEqual(blankProduct('USD'));
		// Nonsense in the address is left out.
		expect(productFromSearch('?plates=-3&pieces=x&price=no&minutes=no', 'USD')).toEqual(
			blankProduct('USD')
		);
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
