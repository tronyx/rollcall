import { describe, expect, it } from 'vitest';
import type { Order, OrderLine } from '#lib/api/types.ts';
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
		filament_id: null,
		filament_name: null,
		color_hex: null,
		notes: null,
		plates: 1,
		plates_printed: 0,
		printed: 0,
		printed_by_hand: 0,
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
