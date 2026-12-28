// What your orders came to: worked out in the browser from the orders list.
import type { Order } from '#lib/api/types.ts';
import { itemKey, OPEN_STATUSES } from '#lib/util/orders.ts';

/** One row of a ranking: an item, a customer or where it sold. */
export interface Sale {
	key: string;
	label: string;
	orders: number;
	pieces: number;
	/** In the main currency. */
	amount: number;
}

export interface MonthSales {
	/** "2026-12". */
	month: string;
	orders: number;
	amount: number;
}

export interface OrderStats {
	/** The currency most orders are in; amounts are in it. */
	currency: string;
	/** Orders in other currencies, by currency: counted, but not in the amounts. */
	others: Record<string, number>;
	/** Orders sold: confirmed or further on, not cancelled. */
	orders: number;
	pieces: number;
	/** What they came to, discount, shipping and tax included. */
	sold: number;
	/** The items, less the discounts. */
	items: number;
	average: number;
	/** Items less discount and what counted prints cost, over the orders with prints counted. */
	made: number;
	madeOrders: number;
	/** Sold and not paid yet. */
	unpaid: number;
	/** Now, whatever the range. */
	open: number;
	quotes: number;
	quoteValue: number;
	months: MonthSales[];
	byItem: Sale[];
	byCustomer: Sale[];
	bySource: Sale[];
}

const OPEN = new Set<string>(OPEN_STATUSES);
const SOLD = new Set([...OPEN, 'shipped', 'completed']);

function monthOf(d: Date): string {
	return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`;
}

function cents(n: number): number {
	return Math.round(n * 100) / 100;
}

/** The months from `first` to `last`, both "YYYY-MM". */
function monthsBetween(first: string, last: string): string[] {
	const out: string[] = [];
	let [y, m] = first.split('-').map(Number);
	const [ly, lm] = last.split('-').map(Number);
	while (y < ly || (y === ly && m <= lm)) {
		out.push(`${y}-${String(m).padStart(2, '0')}`);
		m += 1;
		if (m > 12) {
			m = 1;
			y += 1;
		}
	}
	return out;
}

function add(map: Map<string, Sale>, key: string, label: string, pieces: number, amount: number) {
	const s = map.get(key) ?? { key, label, orders: 0, pieces: 0, amount: 0 };
	s.orders += 1;
	s.pieces += pieces;
	s.amount += amount;
	map.set(key, s);
}

function ranked(map: Map<string, Sale>, by: 'amount' | 'pieces'): Sale[] {
	return [...map.values()]
		.map((s) => ({ ...s, amount: cents(s.amount) }))
		.sort((a, b) => b[by] - a[by] || b.amount - a.amount || a.label.localeCompare(b.label));
}

/**
 * Orders sold in the last `months` months, this one included (0 for all of
 * them), by when each was made.
 */
export function orderStats(all: Order[], months: number, today = new Date()): OrderStats {
	const thisMonth = monthOf(today);
	const start = months
		? monthOf(new Date(today.getFullYear(), today.getMonth() - (months - 1), 1))
		: null;
	// By the month it was ordered: an Etsy order can come in weeks later.
	const orderedIn = (o: Order) => o.ordered_on.slice(0, 7);
	const sold = all.filter((o) => SOLD.has(o.status) && (!start || orderedIn(o) >= start));

	const perCurrency = new Map<string, number>();
	for (const o of sold) perCurrency.set(o.currency, (perCurrency.get(o.currency) ?? 0) + 1);
	const currency =
		[...perCurrency.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? all[0]?.currency ?? 'USD';
	const others = Object.fromEntries([...perCurrency].filter(([c]) => c !== currency));

	const first = start ?? (sold.length ? sold.map(orderedIn).sort()[0] : thisMonth);
	const months_ = new Map<string, MonthSales>(
		monthsBetween(first, thisMonth).map((m) => [m, { month: m, orders: 0, amount: 0 }])
	);
	const byItem = new Map<string, Sale>();
	const byCustomer = new Map<string, Sale>();
	const bySource = new Map<string, Sale>();

	let pieces = 0;
	let total = 0;
	let items = 0;
	let made = 0;
	let madeOrders = 0;
	let unpaid = 0;
	for (const o of sold) {
		pieces += o.pieces;
		const mine = o.currency === currency;
		const month = months_.get(orderedIn(o));
		if (month) month.orders += 1;
		if (!mine) continue;
		total += o.total;
		items += o.subtotal - o.discount;
		if (month) month.amount += o.total;
		if (o.profit != null) {
			made += o.profit;
			madeOrders += 1;
		}
		if (o.balance > 0) unpaid += o.balance;
		// An item is known by its model, else by what it's called, whatever
		// its case or a plural "s".
		const seen = new Set<string>();
		for (const i of o.items) {
			const key = i.model_id ?? `d:${itemKey(i.description)}`;
			const amount = i.quantity * i.unit_price;
			const s = byItem.get(key) ?? {
				key,
				label: i.model_name ?? i.description,
				orders: 0,
				pieces: 0,
				amount: 0
			};
			if (!seen.has(key)) s.orders += 1;
			seen.add(key);
			s.pieces += i.quantity;
			s.amount += amount;
			byItem.set(key, s);
		}
		add(byCustomer, o.customer_id ?? '', o.customer_name ?? 'No customer', o.pieces, o.total);
		const source = o.source?.trim() || '';
		add(bySource, source.toLowerCase(), source || 'Not said', o.pieces, o.total);
	}

	const open = all.filter((o) => OPEN.has(o.status)).length;
	const quoted = all.filter((o) => o.status === 'quote');
	return {
		currency,
		others,
		orders: sold.length,
		pieces,
		sold: cents(total),
		items: cents(items),
		average:
			sold.length && total ? cents(total / sold.filter((o) => o.currency === currency).length) : 0,
		made: cents(made),
		madeOrders,
		unpaid: cents(unpaid),
		open,
		quotes: quoted.length,
		quoteValue: cents(
			quoted.filter((o) => o.currency === currency).reduce((s, o) => s + o.total, 0)
		),
		months: [...months_.values()].map((m) => ({ ...m, amount: cents(m.amount) })),
		byItem: ranked(byItem, 'pieces'),
		byCustomer: ranked(byCustomer, 'amount'),
		bySource: ranked(bySource, 'amount')
	};
}
