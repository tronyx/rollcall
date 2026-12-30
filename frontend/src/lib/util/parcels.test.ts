import { describe, expect, it } from 'vitest';
import type { Order, Package, Product } from '#lib/api/types.ts';
import { packedWeight, sizeText } from './parcels.ts';

const product = (option: string, weight_oz: number | null) =>
	({ weight_oz, options: [{ id: option }] }) as unknown as Product;
const order = (...items: [string | null, number][]) =>
	({
		items: items.map(([product_option_id, quantity]) => ({ product_option_id, quantity }))
	}) as unknown as Order;
const box = { length_in: 8, width_in: 6.5, height_in: 4, weight_oz: 3.2 } as Package;

describe('parcels', () => {
	it('writes a size', () => {
		expect(sizeText(box)).toBe('8 × 6.5 × 4 in');
		expect(sizeText({ ...box, height_in: null })).toBe('8 × 6.5 in');
	});

	it('adds up what an order weighs, or says nothing when a part is missing', () => {
		const all = [product('a', 6.1), product('b', 0.5), product('c', null)];
		expect(packedWeight(order(['a', 2], ['b', 1]), all, box)).toBe(15.9);
		expect(packedWeight(order(['a', 1]), all, undefined)).toBe(6.1);
		expect(packedWeight(order(['a', 1], ['c', 1]), all, box)).toBeNull();
		expect(packedWeight(order(['a', 1], [null, 1]), all, box)).toBeNull();
		expect(packedWeight(order(), all, box)).toBeNull();
	});
});
