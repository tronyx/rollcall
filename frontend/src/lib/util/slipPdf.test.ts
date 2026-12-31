import { describe, expect, it } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { slipFileName, slipOf, slipsPdf } from './slipPdf.ts';

const order = (n: number, extra: Record<string, unknown> = {}) =>
	({
		id: `o${n}`,
		number: n,
		status: 'ready',
		source: 'Etsy',
		external_ref: '3412',
		currency: 'USD',
		ordered_on: '2026-12-20',
		delivery_method: 'ship',
		invoice_note: null,
		customer_details: {
			name: 'Pat Doe',
			company: null,
			email: 'pat@example.com',
			phone: '555-0100',
			address: {
				label: 'Home',
				recipient: null,
				line1: '12 Maple Street',
				line2: null,
				city: 'Springfield',
				region: 'IL',
				postal_code: '62701',
				country: null
			},
			billing: null,
			copied_at: '2026-12-20T10:00:00Z'
		},
		items: [
			{
				id: 'i1',
				description: 'Dragon',
				sku: 'DRG-1',
				quantity: 2,
				unit_price: 40,
				filament_name: 'Elegoo PLA Red'
			},
			{ id: 'i2', description: 'Dice tower', quantity: 1, unit_price: 25, filament_name: null }
		],
		...extra
	}) as unknown as Order;

describe('packing slips', () => {
	it('says where it goes and what is in the box, with no prices', () => {
		const s = slipOf(order(12), { note: 'Thank you!' });
		expect(s.heading).toBe('Ship to');
		expect(s.to).toEqual(['Pat Doe', '12 Maple Street', 'Springfield, IL 62701']);
		expect(s.items).toEqual([
			{ description: 'Dragon', detail: 'DRG-1 · Elegoo PLA Red', quantity: 2 },
			{ description: 'Dice tower', detail: null, quantity: 1 }
		]);
		expect(s.pieces).toBe(3);
		expect(s.dated).toBe('Order #12 · Dec 20, 2026');
		expect(s.source).toBe('Etsy #3412');
		// The order's own note wins over the usual one.
		expect(s.note).toBe('Thank you!');
		expect(
			slipOf(order(12, { invoice_note: 'Enjoy the dragons' }), { note: 'Thank you!' }).note
		).toBe('Enjoy the dragons');
	});

	it('names a pickup and leads with a business', () => {
		const pickup = order(3, {
			delivery_method: 'pickup',
			customer_details: { name: 'Lee Ray', company: 'Game Shop', address: null }
		});
		const s = slipOf(pickup, {});
		expect(s.heading).toBe('For pickup');
		expect(s.to).toEqual(['Game Shop', 'Lee Ray']);
	});

	it('makes one page for each order, with no money on it', async () => {
		const doc = await slipsPdf({
			orders: [order(12), order(13)],
			brand: { business_name: "Sam's Prints" }
		});
		expect(doc.getNumberOfPages()).toBe(2);
		const raw = doc.output();
		for (const text of [
			'Packing slip',
			"Sam's Prints",
			'SHIP TO',
			'12 Maple Street',
			'Dragon',
			'Elegoo PLA Red'
		])
			expect(raw).toContain(text);
		expect(raw).not.toContain('$40');
		expect(raw).not.toContain('pat@example.com');
	});

	it('names the file after its order, or several', () => {
		expect(slipFileName([order(12)])).toBe('packing-slip-12.pdf');
		expect(slipFileName([order(12), order(13)])).toBe('packing-slips.pdf');
	});
});
