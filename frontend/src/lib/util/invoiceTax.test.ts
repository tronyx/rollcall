import { describe, expect, it } from 'vitest';
import type { Order, OrderTax, TaxSettings } from '#lib/api/types.ts';
import { invoiceTax } from './invoiceTax.ts';

const settings: TaxSettings = {
	enabled: true,
	country: 'US',
	tax_id_label: "Seller's permit",
	tax_id: 'TX-1234567'
};

function copy(over: Partial<OrderTax> = {}): OrderTax {
	return {
		rate_id: 'r1',
		name: 'Austin, TX',
		label: 'Sales tax',
		source: 'saved',
		prices_include: false,
		shipping_taxed: true,
		round_each: false,
		country: 'US',
		region: 'TX',
		postal_code: '78701',
		parts: [
			{ name: 'Texas', rate: 6.25, taxable_amount: 23, tax_amount: 1.44 },
			{ name: 'City', rate: 1, taxable_amount: 23, tax_amount: 0.23 },
			{ name: 'Transit', rate: 1, taxable_amount: 23, tax_amount: 0.23 }
		],
		total_rate: 8.25,
		shipping_net: 5,
		shipping_tax: 0.41,
		untaxed_reason: null,
		untaxed_note: null,
		seller_tax_id: 'TX-1234567',
		changed_by_hand: false,
		...over
	};
}

function order(over: Record<string, unknown> = {}): Order {
	return {
		status: 'confirmed',
		source: null,
		tax: 1.9,
		tax_included: 0,
		tax_mode: 'rate',
		tax_collected_by: 'seller',
		tax_details: copy(),
		total: 24.9,
		before_tax: 23,
		updated_at: '2026-12-27T15:00:00Z',
		items: [
			{ id: 'i1', taxable: true },
			{ id: 'i2', taxable: true }
		],
		...over
	} as unknown as Order;
}

describe('invoiceTax', () => {
	it('words tax added on top as one line, with its rate', () => {
		const t = invoiceTax(order(), settings);
		expect(t.added).toEqual([{ label: 'Sales tax (8.25%)', amount: 1.9 }]);
		expect(t.included).toEqual([]);
		expect(t.notes).toEqual([]);
		expect(t.sellerId).toBe("Seller's permit: TX-1234567");
		expect(t.title).toBeNull();
	});

	it('gives each tax its own line when each is rounded alone, as GST and QST are', () => {
		const t = invoiceTax(
			order({
				tax: 1.5,
				tax_details: copy({
					label: 'GST/QST',
					round_each: true,
					parts: [
						{ name: 'GST', rate: 5, taxable_amount: 10, tax_amount: 0.5 },
						{ name: 'QST', rate: 9.975, taxable_amount: 10, tax_amount: 1 }
					],
					total_rate: 14.975
				})
			}),
			settings
		);
		expect(t.added).toEqual([
			{ label: 'GST (5%)', amount: 0.5 },
			{ label: 'QST (9.975%)', amount: 1 }
		]);
	});

	it('never adds tax that is inside the prices again', () => {
		const t = invoiceTax(
			order({
				tax: 0,
				tax_included: 6.06,
				total: 36.35,
				before_tax: 30.29,
				tax_details: copy({
					label: 'VAT',
					prices_include: true,
					parts: [{ name: 'VAT', rate: 20, taxable_amount: 36.35, tax_amount: 6.06 }],
					total_rate: 20
				})
			}),
			{ ...settings, country: 'GB', tax_id_label: 'VAT number', tax_id: 'GB123456789' }
		);
		expect(t.added).toEqual([]);
		expect(t.included).toEqual([
			{ label: 'Includes VAT (20%)', amount: 6.06 },
			{ label: 'Total before VAT', amount: 30.29 }
		]);
	});

	it('marks the items the tax leaves out', () => {
		const t = invoiceTax(
			order({
				items: [
					{ id: 'i1', taxable: false },
					{ id: 'i2', taxable: true }
				]
			}),
			settings
		);
		expect([...t.untaxedItems]).toEqual(['i1']);
		expect(invoiceTax(order(), settings).untaxedItems.size).toBe(0);
	});

	it('says why there is no tax', () => {
		const untaxed = (reason: string, note: string | null = null) =>
			invoiceTax(
				order({
					tax: 0,
					tax_mode: 'untaxed',
					tax_details: copy({
						name: 'No tax',
						source: null,
						parts: [],
						total_rate: 0,
						untaxed_reason: reason as OrderTax['untaxed_reason'],
						untaxed_note: note
					})
				}),
				settings
			);
		const t = untaxed('resale', 'Certificate 4471');
		expect(t.added).toEqual([]);
		expect(t.notes).toEqual(['Tax exempt: bought to resell (Certificate 4471)']);
		expect(untaxed('reverse_charge').notes).toEqual([
			'Reverse charge: the customer accounts for the VAT.'
		]);
	});

	it('prints the customer’s VAT number when the tax needs it', () => {
		const sale = (reason: string, tax_id: string | null) =>
			invoiceTax(
				order({
					tax: 0,
					tax_mode: 'untaxed',
					customer_details: { tax_id },
					tax_details: copy({
						parts: [],
						total_rate: 0,
						untaxed_reason: reason as OrderTax['untaxed_reason']
					})
				}),
				settings
			);
		expect(sale('reverse_charge', 'DE123456789').notes).toEqual([
			'Reverse charge: the customer accounts for the VAT.',
			"Customer's VAT number: DE123456789"
		]);
		expect(sale('eu_business', 'FR12345678901').notes).toContain(
			"Customer's VAT number: FR12345678901"
		);
		// An exempt sale, or one with no number, says none.
		expect(sale('resale', 'DE123456789').notes.join()).not.toContain('VAT number');
		expect(sale('reverse_charge', null).notes).toHaveLength(1);
	});

	it('says a quote’s worked-out tax may change', () => {
		const t = invoiceTax(order({ status: 'quote' }), settings);
		expect(t.notes).toEqual(['Tax worked out with the rates on Dec 27, 2026. It may change.']);
	});

	it('says who collected the tax when a marketplace did', () => {
		const t = invoiceTax(
			order({
				tax_mode: 'manual',
				tax_details: null,
				tax_collected_by: 'marketplace',
				source: 'Etsy'
			}),
			settings
		);
		expect(t.added).toEqual([{ label: 'Sales tax, collected by Etsy', amount: 1.9 }]);
	});

	it('keeps the typed Tax line, and no tax ID, for a shop that has tax off', () => {
		const off = { enabled: false, country: null, tax_id_label: null, tax_id: null };
		const typed = order({ tax_mode: 'manual', tax_details: null, tax: 2 });
		const t = invoiceTax(typed, off);
		expect(t.added).toEqual([{ label: 'Tax', amount: 2 }]);
		expect(t.sellerId).toBeNull();
		expect(invoiceTax({ ...typed, tax: 0 }, off).added).toEqual([]);
		expect(invoiceTax(typed, null).added).toEqual([{ label: 'Tax', amount: 2 }]);
	});

	it('calls an Australian invoice a tax invoice once there is an ABN', () => {
		const au = { enabled: true, country: 'AU', tax_id_label: 'ABN', tax_id: '51 824 753 556' };
		expect(invoiceTax(order({ tax_details: copy({ seller_tax_id: null }) }), au).title).toBe(
			'Tax invoice'
		);
		expect(invoiceTax(order({ status: 'quote' }), au).title).toBeNull();
		expect(
			invoiceTax(order({ tax_details: copy({ seller_tax_id: null }) }), { ...au, tax_id: null })
				.title
		).toBeNull();
	});
});
