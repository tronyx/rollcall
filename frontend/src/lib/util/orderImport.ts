// Orders from another shop's file: which of its columns is which, and its
// rows as orders to add. An order with several items has a row for each.
import type { ImportOrder, OrderStatus } from '#lib/api/types.ts';
import {
	CUSTOMER_COLUMNS,
	guessCustomerColumns,
	toCustomers,
	type CustomerColumn
} from '#lib/util/customerImport.ts';
import { guessColumns, unguard } from '#lib/util/tableFile.ts';

type PersonColumn = Exclude<CustomerColumn, 'tags' | 'notes'>;
export type OrderColumn =
	| PersonColumn
	| 'number'
	| 'ordered_on'
	| 'status'
	| 'shipped'
	| 'cancelled'
	| 'paid'
	| 'paid_on'
	| 'item'
	| 'sku'
	| 'quantity'
	| 'price'
	| 'discount'
	| 'shipping'
	| 'tax'
	| 'total'
	| 'currency'
	| 'recipient'
	| 'carrier'
	| 'tracking'
	| 'notes';
export type OrderMap = Partial<Record<OrderColumn, string>>;

const isPerson = (c: { column: CustomerColumn }): c is { column: PersonColumn; label: string } =>
	c.column !== 'tags' && c.column !== 'notes';
const people = CUSTOMER_COLUMNS.filter(isPerson).map((c) =>
	c.column === 'name' ? { ...c, label: 'Customer' } : c
);

/** The columns to match by hand, in groups, with what to call them. */
export const ORDER_COLUMNS: {
	title: string;
	columns: { column: OrderColumn; label: string }[];
}[] = [
	{
		title: 'The order',
		columns: [
			{ column: 'number', label: 'Order number' },
			{ column: 'ordered_on', label: 'Ordered on' },
			{ column: 'status', label: 'Status' },
			{ column: 'shipped', label: 'Shipped' },
			{ column: 'cancelled', label: 'Cancelled' },
			{ column: 'paid', label: 'Paid' },
			{ column: 'paid_on', label: 'Paid on' },
			{ column: 'carrier', label: 'Carrier' },
			{ column: 'tracking', label: 'Tracking number' },
			{ column: 'notes', label: 'Notes' }
		]
	},
	{
		title: 'Items and money',
		columns: [
			{ column: 'item', label: 'Item' },
			{ column: 'sku', label: 'SKU' },
			{ column: 'quantity', label: 'Quantity' },
			{ column: 'price', label: 'Price of one' },
			{ column: 'discount', label: 'Discount' },
			{ column: 'shipping', label: 'Shipping price' },
			{ column: 'tax', label: 'Tax' },
			{ column: 'total', label: 'Order total' },
			{ column: 'currency', label: 'Currency' }
		]
	},
	{
		title: 'The customer',
		columns: [...people, { column: 'recipient', label: 'Ships to (name)' }]
	}
];

/** What each might be called in someone else's file. */
const NAMES: [OrderColumn, string[]][] = [
	[
		'number',
		['order number', 'order id', 'order no', 'order name', 'external ref', 'order', 'number']
	],
	[
		'ordered_on',
		[
			'order date',
			'ordered on',
			'date ordered',
			'sale date',
			'created at',
			'date created',
			'purchase date',
			'date'
		]
	],
	['paid_on', ['paid at', 'paid on', 'date paid', 'paid date', 'payment date']],
	['paid', ['financial status', 'payment status', 'paid']],
	['shipped', ['fulfilled at', 'ship date', 'date shipped', 'shipped on', 'shipped at', 'shipped']],
	['cancelled', ['cancelled at', 'canceled at', 'cancelled', 'canceled']],
	['status', ['order status', 'fulfillment status', 'status']],
	['sku', ['lineitem sku', 'item sku', 'product sku', 'sku']],
	['quantity', ['lineitem quantity', 'item quantity', 'quantity', 'qty']],
	['price', ['lineitem price', 'item price', 'unit price', 'price', 'price each', 'item cost']],
	[
		'item',
		[
			'lineitem name',
			'item name',
			'product name',
			'item',
			'items',
			'product',
			'description',
			'title'
		]
	],
	['discount', ['discount amount', 'order discount', 'discount', 'discounts']],
	['shipping', ['shipping', 'order shipping', 'shipping cost', 'shipping price', 'postage']],
	['tax', ['taxes', 'tax', 'sales tax', 'order sales tax', 'tax total', 'order tax']],
	['total', ['order total', 'total', 'grand total', 'total amount']],
	['currency', ['currency', 'order currency', 'currency code']],
	['carrier', ['carrier', 'shipping carrier', 'shipping provider']],
	['tracking', ['tracking number', 'tracking', 'tracking no', 'tracking code']],
	['recipient', ['shipping name', 'ship name', 'ship to name', 'recipient', 'delivery name']],
	['notes', ['notes', 'note', 'customer note', 'buyer note', 'comments']]
];

/** Who it's for, where an order's file says it otherwise than a customer's. */
const PEOPLE: [PersonColumn, string[]][] = [
	['name', ['customer name', 'customer', 'billing name', 'buyer name', 'full name', 'buyer']],
	['company', ['shipping company', 'billing company', 'company']],
	['email', ['customer email', 'billing email', 'buyer email', 'email']],
	['phone', ['phone', 'shipping phone', 'billing phone', 'customer phone']],
	['line1', ['shipping address1', 'shipping address 1', 'ship address1', 'ship address 1']],
	['line2', ['shipping address2', 'shipping address 2', 'ship address2', 'ship address 2']],
	['city', ['shipping city', 'ship city']],
	['region', ['shipping province', 'shipping state', 'ship state', 'shipping region']],
	['postal_code', ['shipping zip', 'shipping postcode', 'shipping postal code', 'ship zipcode']],
	['country', ['shipping country', 'ship country']]
];

type Row = Record<string, string>;

/** A first guess at which of the file's columns is which. A column that
 * should hold amounts or dates, and has none that can be read, is left for
 * the person to match. */
export function guessOrderColumns(headers: string[], rows: Row[]): OrderMap {
	const map: OrderMap = guessColumns(headers, [...NAMES, ...PEOPLE]);
	// Shopify calls an order's number its Name.
	if (headers.includes('Name') && headers.includes('Lineitem name')) {
		if (map.name === 'Name') delete map.name;
		map.number = 'Name';
	}
	// An item's total isn't its order's.
	if (/item|line/i.test(map.total ?? '')) delete map.total;
	const left = headers.filter((h) => !Object.values(map).includes(h));
	const more = guessCustomerColumns(left);
	for (const { column } of people) map[column] ??= more[column];
	if (map.name && map.first_name) delete map.first_name;
	if (map.name && map.last_name) delete map.last_name;
	// The one name there is, is the customer's.
	if (!map.name && !map.first_name && map.recipient) {
		map.name = map.recipient;
		delete map.recipient;
	}

	const reads = (column: OrderColumn, ok: (v: string) => boolean) => {
		const h = map[column];
		if (!h) return;
		const values = rows.map((r) => (r[h] ?? '').trim()).filter(Boolean);
		if (values.length && !values.some(ok)) delete map[column];
	};
	for (const c of ['price', 'discount', 'shipping', 'tax', 'total', 'quantity'] as const)
		reads(c, (v) => amount(v) !== null);
	for (const c of ['ordered_on', 'paid_on'] as const) reads(c, (v) => !!date(v, false));
	reads('currency', (v) => /^[a-z]{3}$/i.test(v));
	return map;
}

/** An amount of money however it's written: `$1,234.50`, `1.234,50 €`,
 * `(5.00)`. Null when it isn't one. */
export function amount(v: string): number | null {
	const t = v.replace(/^\((.*)\)$/, '-$1').replace(/[\s\u00a0'’]/g, '');
	const m = t.match(/^(-?)([^\d.,-]{0,4})(-?)(\d[\d.,]*|[.,]\d+)([^\d.,-]{0,4})$/);
	if (!m) return null;
	let n = m[4];
	const dot = n.lastIndexOf('.');
	const comma = n.lastIndexOf(',');
	if (dot >= 0 && comma >= 0) {
		// The last of the two starts the cents.
		n = dot > comma ? n.replaceAll(',', '') : n.replaceAll('.', '').replace(',', '.');
	} else if (comma >= 0) {
		// "12,50" is twelve and a half; "1,250" is over a thousand.
		n = /^\d*,\d{1,2}$/.test(n) ? n.replace(',', '.') : n.replaceAll(',', '');
	} else if (n.split('.').length > 2) n = n.replaceAll('.', '');
	const value = Number(n);
	return Number.isFinite(value) ? (m[1] || m[3] ? -value : value) : null;
}

const MONTHS = 'jan feb mar apr may jun jul aug sep oct nov dec'.split(' ');
const SHORT = /^(\d{1,2})([/.-])(\d{1,2})\2(\d{4}|\d{2})(?!\d)/;

/** A day however it's written, as `2026-10-02`; empty when it isn't one. */
export function date(v: string, dayFirst: boolean): string {
	const day = (y: string, m: number, d: string) => {
		const year = Number(y) + (y.length === 2 ? 2000 : 0);
		const at = new Date(Date.UTC(year, m - 1, Number(d)));
		return at.getUTCMonth() === m - 1 && at.getUTCDate() === Number(d)
			? at.toISOString().slice(0, 10)
			: '';
	};
	let m = v.match(/^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?!\d)/);
	if (m) return day(m[1], Number(m[2]), m[3]);
	m = v.match(SHORT);
	// With dots the day is always first.
	if (m)
		return dayFirst || m[2] === '.' ? day(m[4], Number(m[3]), m[1]) : day(m[4], Number(m[1]), m[3]);
	const month = (name: string) => MONTHS.indexOf(name.slice(0, 3).toLowerCase()) + 1;
	m = v.match(/\b([a-z]{3,9})\.? (\d{1,2})(?:st|nd|rd|th)?,? (\d{4})\b/i);
	if (m && month(m[1])) return day(m[3], month(m[1]), m[2]);
	m = v.match(/\b(\d{1,2})(?:st|nd|rd|th)?[ -]([a-z]{3,9})\.?,?[ -](\d{4})\b/i);
	if (m && month(m[2])) return day(m[3], month(m[2]), m[1]);
	return '';
}

/** Whether the file's dates, like 02/10/2026, have the day first: null
 * when they could be read both ways, and undefined when none are like that. */
export function dayComesFirst(rows: Row[], map: OrderMap): boolean | null | undefined {
	let some = false;
	for (const h of [map.ordered_on, map.paid_on]) {
		if (!h) continue;
		for (const r of rows) {
			const m = (r[h] ?? '').trim().match(SHORT);
			if (!m || m[2] === '.') continue;
			if (Number(m[1]) > 12) return true;
			if (Number(m[3]) > 12) return false;
			some = some || m[1] !== m[3];
		}
	}
	return some ? null : undefined;
}

const plain = (v: string) =>
	v
		.toLowerCase()
		.replace(/^wc-/, '')
		.replace(/[\s_-]+/g, ' ')
		.trim();

const words = (list: string) => new Set(list.split(','));
const NO = words('no,false,n,0,none,null');
const YES = words('yes,true,y,1,x');
const UNPAID = words(
	'unpaid,not paid,pending,pending payment,authorized,authorised,failed,expired,due,open,overdue,on hold,partially paid,part paid'
);
const PAID = words(
	'paid,paid in full,complete,completed,succeeded,captured,partially refunded,partly refunded'
);
const PARTLY = words('partially paid,part paid,partially refunded,partly refunded');
const UNDONE = words('refunded,fully refunded,voided,void,cancelled,canceled,charged back');
const STATUS: [OrderStatus, Set<string>][] = [
	['quote', words('quote,draft,estimate')],
	[
		'confirmed',
		words(
			'confirmed,new,open,processing,in progress,unfulfilled,not fulfilled,partial,partially fulfilled,unshipped,not shipped,awaiting shipment,awaiting fulfillment,paid,pending,pending payment,on hold,accepted'
		)
	],
	['printing', words('printing')],
	['assembling', words('assembling')],
	['ready', words('ready,ready to ship')],
	['pickup', words('pickup,pending pickup,ready for pickup')],
	['delivery', words('delivery,pending delivery,out for delivery')],
	['shipped', words('shipped,fulfilled,dispatched,sent,in transit')],
	['completed', words('completed,complete,delivered,done,closed,finished,archived')],
	['cancelled', new Set([...UNDONE, 'failed', 'trash', 'expired'])]
];

const cents = (n: number) => Math.round(n * 100) / 100;

export type Mismatch = { number: string; ours: number; theirs: number };

/** The file's rows as orders to add, and what to say about them. */
export function toOrders(
	rows: Row[],
	map: OrderMap,
	{ dayFirst, otherwise }: { dayFirst: boolean; otherwise: OrderStatus }
) {
	/** What can't be read; nothing is added while there's any. */
	const problems: string[] = [];
	/** Statuses that say nothing to Rollcall. */
	const unknown: string[] = [];
	const mismatched: Mismatch[] = [];
	const orders: ImportOrder[] = [];
	let itemless = 0;
	let unnumbered = 0;
	let partly = 0;
	let taxInPrices = false;

	const cell = (r: Row, column: OrderColumn) => {
		const h = map[column];
		return h ? unguard((r[h] ?? '').trim()).trim() : '';
	};
	const groups = new Map<string, Row[]>();
	rows.forEach((r, i) => {
		const number = cell(r, 'number');
		const key = number ? number.toLowerCase() : `row ${i}\n`;
		groups.set(key, [...(groups.get(key) ?? []), r]);
	});

	for (const group of groups.values()) {
		// What's about the whole order is on its first row, or on each.
		const c = (column: OrderColumn) => {
			for (const r of group) {
				const v = cell(r, column);
				if (v) return v;
			}
			return '';
		};
		const number = c('number');
		const at = number || `Row ${rows.indexOf(group[0]) + 1}`;
		const money = (v: string) => {
			if (!v) return 0;
			const n = amount(v);
			if (n === null) problems.push(`${at}: “${v}” isn’t an amount`);
			return n ?? 0;
		};
		const day = (column: OrderColumn) => {
			const v = c(column);
			if (!v) return undefined;
			const d = date(v, dayFirst);
			if (!d) problems.push(`${at}: “${v}” isn’t a date`);
			return d || undefined;
		};

		const discount = Math.abs(money(c('discount')));
		const shipping = money(c('shipping'));
		const tax = money(c('tax'));
		const total = c('total') ? money(c('total')) : null;
		const items: ImportOrder['items'] = [];
		let priced = false;
		for (const r of group) {
			const sku = cell(r, 'sku');
			const description = cell(r, 'item') || sku;
			if (!description) continue;
			const q = cell(r, 'quantity');
			const quantity = q ? amount(q) : 1;
			if (quantity === null || !Number.isInteger(quantity) || quantity < 1)
				problems.push(`${at}: “${q}” isn’t a quantity`);
			if (cell(r, 'price')) priced = true;
			items.push({
				description,
				quantity: quantity ?? 1,
				unit_price: money(cell(r, 'price')),
				sku: sku || undefined
			});
		}
		if (!items.length && total) items.push({ description: `Order ${number}`.trim(), quantity: 1 });
		if (!items.length) {
			itemless++;
			continue;
		}
		// Only a total for the one thing sold: that's its price.
		if (!priced && items.length === 1 && total !== null) {
			const each = (total - tax - shipping + discount) / (items[0].quantity ?? 1);
			if (each >= 0 && Math.abs(each - cents(each)) < 1e-6) items[0].unit_price = cents(each);
		}
		const goods = items.reduce((n, i) => n + (i.quantity ?? 1) * (i.unit_price ?? 0), 0);
		const ours = cents(goods + shipping + tax - discount);
		if (total !== null && Math.abs(ours - total) > 0.005) {
			mismatched.push({ number: at, ours, theirs: total });
			if (tax && Math.abs(ours - tax - total) <= 0.005) taxInPrices = true;
		}

		const said = (v: string, sets: Set<string>[]) => {
			const known = !v || NO.has(v) || YES.has(v) || sets.some((s) => s.has(v));
			if (!known && !unknown.includes(v)) unknown.push(v);
		};
		const flag = (column: OrderColumn) => {
			const v = plain(c(column));
			return !!v && !NO.has(v);
		};
		const paidWord = plain(c('paid'));
		const paidDay = date(c('paid'), dayFirst);
		// Some files say how much was paid.
		const paidSum = YES.has(paidWord) || paidDay ? null : amount(c('paid'));
		if (!paidDay && paidSum === null) said(paidWord, [PAID, UNPAID, UNDONE]);
		const paidOn = day('paid_on') ?? (paidDay || undefined);
		const statusWord = plain(c('status'));
		let status = STATUS.find(([, known]) => known.has(statusWord))?.[0];
		if (statusWord && !status) said(statusWord, []);
		status ??= otherwise;
		if (flag('shipped') && (!statusWord || status === 'confirmed')) {
			const v = plain(c('shipped'));
			const known = STATUS.find(([, s]) => s.has(v))?.[0];
			if (!known || known === 'shipped' || known === 'completed') status = 'shipped';
		}
		if (flag('cancelled') || UNDONE.has(paidWord)) status = 'cancelled';
		if (PARTLY.has(paidWord) || (paidSum && paidSum < ours)) partly++;
		const paid =
			!UNDONE.has(paidWord) &&
			(paidSum !== null
				? paidSum > 0 && paidSum >= ours
				: paidWord
					? !!paidDay || YES.has(paidWord) || PAID.has(paidWord)
					: !!paidOn);

		// The first of the order's rows that says each thing, as one row.
		const merged: Row = {};
		for (const r of group) for (const [h, v] of Object.entries(r)) if (!merged[h]) merged[h] = v;
		const person = Object.fromEntries(people.map(({ column }) => [column, map[column]]));
		const [customer] = toCustomers([merged], person).customers;
		const recipient = c('recipient');
		const address = customer?.addresses?.[0];
		if (address && recipient && recipient.toLowerCase() !== customer.name.toLowerCase())
			address.recipient = recipient;

		if (!number) unnumbered++;
		orders.push({
			number: number || undefined,
			customer,
			status,
			ordered_on: day('ordered_on'),
			paid,
			paid_on: paid ? paidOn : undefined,
			currency: c('currency') || undefined,
			discount,
			shipping,
			tax,
			carrier: c('carrier') || undefined,
			tracking: c('tracking') || undefined,
			notes: c('notes') || undefined,
			items
		});
	}
	return { orders, problems, unknown, mismatched, taxInPrices, itemless, unnumbered, partly };
}

/** What an order comes to. */
export function orderTotal(o: ImportOrder): number {
	const goods = o.items.reduce((n, i) => n + (i.quantity ?? 1) * (i.unit_price ?? 0), 0);
	return cents(goods + (o.shipping ?? 0) + (o.tax ?? 0) - (o.discount ?? 0));
}

/** Where a file is from, when its columns give it away. */
export function guessSource(headers: string[]): string {
	if (headers.includes('Lineitem name')) return 'Shopify';
	if (headers.includes('Sale Date') && headers.includes('Ship Name')) return 'Etsy';
	return '';
}
