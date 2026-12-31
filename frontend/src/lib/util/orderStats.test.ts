import { describe, expect, it } from 'vitest';
import type { Credit, Order, OrderLine } from '#lib/api/types.ts';
import { orderStats } from './orderStats.ts';

let n = 0;
function line(
	description: string,
	quantity: number,
	unit_price: number,
	model?: string
): OrderLine {
	return {
		id: `i${++n}`,
		description,
		quantity,
		unit_price,
		model_id: model ?? null,
		model_name: model ? `Model ${model}` : null,
		sku: null,
		product_option_id: null,
		product_id: null,
		from_listing: false,
		remembered_option_id: null,
		filament_id: null,
		filament_name: null,
		color_hex: null,
		notes: null,
		plates: 1,
		plates_printed: 0,
		printed: 0,
		printed_by_hand: 0,
		in_stock: 0,
		from_stock: 0,
		prints: [],
		taxable: true,
		discount_share: null,
		tax_amount: null
	};
}

function order(o: Partial<Order> & { items: OrderLine[] }): Order {
	const subtotal = o.items.reduce((s, i) => s + i.quantity * i.unit_price, 0);
	const discount = o.discount ?? 0;
	const shipping = o.shipping ?? 0;
	return {
		id: `o${++n}`,
		number: n,
		customer_id: null,
		customer_name: null,
		address_id: null,
		address: null,
		status: 'completed',
		source: null,
		external_ref: null,
		currency: 'USD',
		tax: 0,
		due_date: null,
		delivery_method: 'ship',
		paid_at: '2026-12-01T00:00:00Z',
		shipped_at: null,
		carrier: null,
		tracking: null,
		notes: null,
		created_at: '2026-12-01T12:00:00Z',
		updated_at: '2026-12-01T12:00:00Z',
		ordered_on: (o.created_at ?? '2026-12-01').slice(0, 10),
		pieces: o.items.reduce((s, i) => s + i.quantity, 0),
		printed: 0,
		grams: 0,
		cost: null,
		profit: null,
		events: [],
		subtotal,
		total: subtotal - discount + shipping,
		payments: [],
		amount_paid: subtotal - discount + shipping,
		balance: 0,
		...o,
		discount,
		shipping
	} as Order;
}

const today = new Date('2026-12-15T12:00:00');

describe('orderStats', () => {
	it('adds up what the orders with prints counted cost', () => {
		const all = [
			order({
				items: [line('Dragon', 1, 40)],
				cost: 5,
				profit: 20,
				fees: 1.46,
				postage: 4.5,
				costs: [
					{ label: 'Box', amount: 1 },
					{ label: 'Ribbon', amount: 0.04 }
				],
				labor_cost: 8
			}),
			order({ items: [line('Vase', 1, 10)], fees: 3 })
		];
		expect(orderStats(all, 12, today).costs).toEqual({
			prints: 5,
			fees: 1.46,
			postage: 4.5,
			other: 1.04,
			time: 8
		});
	});
	it('adds up the orders sold in the range, leaving out quotes and cancelled ones', () => {
		const orders = [
			order({
				customer_id: 'c1',
				customer_name: 'Dana',
				source: 'Etsy',
				items: [line('Dragon', 2, 12, 'm1'), line('Stand', 1, 6)],
				shipping: 4,
				profit: 20
			}),
			order({
				customer_id: 'c2',
				customer_name: 'Sam',
				source: 'etsy',
				paid_at: null,
				amount_paid: 0,
				balance: 12,
				status: 'printing',
				created_at: '2026-11-03T12:00:00Z',
				items: [line('Red dragon', 1, 12, 'm1')]
			}),
			order({ status: 'quote', items: [line('Vase', 1, 30)] }),
			order({ status: 'cancelled', items: [line('Vase', 1, 30)] }),
			order({ created_at: '2025-01-01T12:00:00Z', items: [line('Old', 1, 100)] })
		];
		const s = orderStats(orders, 3, today);
		expect(s.orders).toBe(2);
		expect(s.pieces).toBe(4);
		expect(s.sold).toBe(46);
		expect(s.items).toBe(42);
		expect(s.average).toBe(23);
		expect(s.made).toBe(20);
		expect(s.madeOrders).toBe(1);
		expect(s.unpaid).toBe(12);
		expect(s.open).toBe(1);
		expect(s.quotes).toBe(1);
		expect(s.quoteValue).toBe(30);
		expect(s.months.map((m) => m.month)).toEqual(['2026-10', '2026-11', '2026-12']);
		expect(s.months.map((m) => m.amount)).toEqual([0, 12, 34]);
		// The model joins both dragons; the stand goes by its name.
		expect(s.byItem[0]).toMatchObject({ label: 'Model m1', pieces: 3, amount: 36, orders: 2 });
		expect(s.byItem[1]).toMatchObject({ label: 'Stand', pieces: 1 });
		expect(s.byCustomer.map((c) => c.label)).toEqual(['Dana', 'Sam']);
		expect(s.bySource).toHaveLength(1);
		expect(s.bySource[0]).toMatchObject({ label: 'Etsy', orders: 2, amount: 46 });

		const all = orderStats(orders, 0, today);
		expect(all.orders).toBe(3);
		expect(all.months[0].month).toBe('2025-01');
		expect(all.months).toHaveLength(24);
	});

	it('counts an order in the month it was ordered, not the month it came in', () => {
		const s = orderStats(
			[
				order({
					created_at: '2026-12-10T12:00:00Z',
					ordered_on: '2026-11-28',
					items: [line('Dragon', 1, 20)]
				})
			],
			3,
			today
		);
		expect(s.months.map((m) => m.amount)).toEqual([0, 20, 0]);
	});

	it('works in the currency most orders use', () => {
		const s = orderStats(
			[
				order({ currency: 'EUR', items: [line('A', 1, 10)] }),
				order({ currency: 'EUR', items: [line('B', 1, 10)] }),
				order({ currency: 'USD', items: [line('C', 1, 99)] })
			],
			12,
			today
		);
		expect(s.currency).toBe('EUR');
		expect(s.sold).toBe(20);
		expect(s.others).toEqual({ USD: 1 });
		expect(s.orders).toBe(3);
	});

	it('counts an order being assembled as sold and open', () => {
		const s = orderStats(
			[order({ status: 'assembling', items: [line('Dragon', 1, 12)] })],
			3,
			today
		);
		expect(s.orders).toBe(1);
		expect(s.sold).toBe(12);
		expect(s.open).toBe(1);
	});

	it('counts an order waiting to be dropped off as sold and open', () => {
		const s = orderStats([order({ status: 'delivery', items: [line('Dragon', 1, 12)] })], 3, today);
		expect(s.sold).toBe(12);
		expect(s.open).toBe(1);
	});

	it('has nothing to add up without orders', () => {
		const s = orderStats([], 6, today);
		expect(s.orders).toBe(0);
		expect(s.average).toBe(0);
		expect(s.months).toHaveLength(6);
	});
});

describe('orderStats with tax and credit notes', () => {
	const credit = (c: Partial<Credit>): Credit => ({
		id: 'c1',
		number: 1,
		credited_on: '2026-12-10',
		shipping: 0,
		shipping_tax: 0,
		tax_estimated: false,
		reason: null,
		note: null,
		refund_id: null,
		taxes: [],
		created_at: '2026-12-10T10:00:00Z',
		charged: 0,
		tax: 0,
		money: 0,
		items: [],
		...c
	});

	it('takes credit notes off what was sold', () => {
		const dragon = line('Dragon', 2, 18);
		const o = order({
			items: [dragon],
			tax: 2.97,
			total: 38.97,
			before_tax: 36,
			credited: 19.49,
			net_total: 19.48,
			credits: [
				credit({
					charged: 18,
					tax: 1.49,
					money: 19.49,
					items: [{ item_id: dragon.id, quantity: 1, charged: 18, tax: 1.49 }]
				})
			]
		} as Partial<Order> & { items: OrderLine[] });
		const s = orderStats([o], 6, today);
		expect(s.sold).toBe(19.48);
		expect(s.months.at(-1)?.amount).toBe(19.48);
		expect(s.byCustomer[0].amount).toBe(19.48);
		// Without tax: what was sold before tax, less what came back before tax.
		const w = orderStats([o], 6, today, { withoutTax: true });
		expect(w.sold).toBe(18);
		expect(w.items).toBe(18);
	});

	it('leaves out tax on top, the VAT inside prices, and a marketplace’s tax', () => {
		const vase = { ...line('Vase', 1, 36), tax_amount: 6 };
		const vat = order({
			currency: 'GBP',
			items: [vase],
			tax: 0,
			tax_included: 6,
			tax_mode: 'rate',
			tax_details: { prices_include: true, shipping_tax: 0 },
			before_tax: 30,
			total: 36
		} as unknown as Partial<Order> & { items: OrderLine[] });
		const w = orderStats([vat], 6, today, { withoutTax: true });
		expect(w.sold).toBe(30);
		expect(w.items).toBe(30);
		expect(w.byItem[0].amount).toBe(30);
		// With it, as charged.
		expect(orderStats([vat], 6, today).sold).toBe(36);

		const etsy = order({
			items: [line('Dragon', 3, 10)],
			discount: 3,
			shipping: 5,
			tax: 2.49,
			total: 34.49,
			before_tax: 32,
			tax_collected_by: 'marketplace'
		} as Partial<Order> & { items: OrderLine[] });
		expect(orderStats([etsy], 6, today, { withoutTax: true }).sold).toBe(32);
		expect(orderStats([etsy], 6, today).sold).toBe(34.49);
	});
});
