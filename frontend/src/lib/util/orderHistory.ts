// How an order's history reads: each change as a title and a few short
// lines saying what it was.
import type { HistoryEntry, OrderStatus } from '#lib/api/types.ts';
import { dateOnly, dateTime, money } from '#lib/util/format.ts';
import { DELIVERY_METHODS, statusOf } from '#lib/util/orders.ts';

type Pair = [unknown, unknown];

const FIELDS: Record<string, string> = {
	customer_id: 'Customer',
	address_id: 'Address',
	billing_address_id: 'Billing address',
	status: 'Status',
	source: 'Source',
	external_ref: 'Reference',
	currency: 'Currency',
	discount: 'Discount',
	shipping: 'Shipping',
	tax: 'Tax',
	tax_mode: 'Tax set by',
	tax_included: 'Tax in prices',
	tax_rate: 'Tax rate',
	ordered_on: 'Ordered',
	due_date: 'Due',
	payment_due_on: 'Pay by',
	valid_until: 'Valid until',
	deposit: 'Deposit',
	delivery_method: 'Delivery',
	carrier: 'Carrier',
	tracking: 'Tracking number',
	notes: 'Notes',
	invoice_note: 'Invoice note',
	items: 'Items',
	postage: 'Postage',
	costs: 'Costs',
	labor_minutes: 'Minutes of your time',
	labor_rate: 'Your time, per hour'
};
/** The customer's details an order keeps, as its history names them. */
const DETAILS: Record<string, string> = {
	name: 'Name',
	company: 'Business',
	email: 'Email',
	phone: 'Phone',
	recipient: 'Recipient',
	line1: 'Street',
	line2: 'Apartment or suite',
	city: 'City',
	region: 'State or region',
	postal_code: 'Postal code',
	country: 'Country',
	billing: 'Billing address'
};
const MONEY = new Set(['discount', 'shipping', 'tax', 'tax_included', 'postage', 'labor_rate']);
const TAX_MODES: Record<string, string> = { manual: 'Typed', rate: 'Rate', untaxed: 'No tax' };
const DATES = new Set(['ordered_on', 'due_date', 'payment_due_on', 'valid_until']);
/** Ids that say nothing on their own: only that they changed. */
const IDS = new Set(['customer_id', 'address_id', 'billing_address_id']);

function shown(field: string, v: unknown, currency: string): string {
	if (v === null || v === undefined || v === '') return 'none';
	if (MONEY.has(field)) return money(Number(v), currency);
	// A percent, as "50%", or an amount.
	if (field === 'deposit') return typeof v === 'number' ? money(v, currency) : String(v);
	if (DATES.has(field)) return dateOnly(String(v));
	if (field === 'status') return statusOf(v as OrderStatus).label;
	if (field === 'tax_mode') return TAX_MODES[String(v)] ?? String(v);
	if (field === 'delivery_method')
		return DELIVERY_METHODS.find((m) => m.value === v)?.label ?? String(v);
	return String(v);
}

function pairs(e: HistoryEntry): [string, Pair][] {
	return Object.entries((e.changes ?? {}) as Record<string, Pair>);
}

function after(e: HistoryEntry, field: string): unknown {
	return ((e.changes ?? {}) as Record<string, Pair>)[field]?.[1] ?? null;
}

function before(e: HistoryEntry, field: string): unknown {
	return ((e.changes ?? {}) as Record<string, Pair>)[field]?.[0] ?? null;
}

/** An order's costs as "Box $1.00, Ribbon $6.00". */
function costList(v: unknown, currency: string): string {
	const all = (Array.isArray(v) ? v : []) as { label: string; amount: number }[];
	return all.map((c) => `${c.label} ${money(c.amount, currency)}`).join(', ') || 'none';
}

/** One changed order field, as "Shipping: $5.00 → $7.50". */
function fieldLine(field: string, [b, a]: Pair, currency: string): string | null {
	const label = FIELDS[field];
	if (!label) return null;
	if (field === 'items') {
		const n = (v: unknown) => (Array.isArray(v) ? v.length : 0);
		return n(b) === n(a) ? 'Items changed' : `Items: ${n(b)} → ${n(a)}`;
	}
	if (field === 'costs') return `${label}: ${costList(b, currency)} → ${costList(a, currency)}`;
	if (IDS.has(field)) return `${label} changed`;
	if (b === null) return `${label}: ${shown(field, a, currency)}`;
	return `${label}: ${shown(field, b, currency)} → ${shown(field, a, currency)}`;
}

/** A payment as "$5.00 by Cash on Dec 20, 2026". */
function paymentLine(amount: unknown, method: unknown, on: unknown, currency: string): string {
	let s = money(Number(amount), currency);
	if (method) s += ` by ${method}`;
	if (on) s += ` on ${dateOnly(String(on))}`;
	return s;
}

const pieces = (n: unknown) => `${n} ${n === 1 ? 'piece' : 'pieces'}`;

/** What one entry of an order's history says. */
export function describeEntry(
	e: HistoryEntry,
	currency: string
): { title: string; lines: string[] } {
	if (e.entity === 'customer' && e.action === 'merged') {
		const c = (e.changes ?? {}) as { from?: string; orders?: number };
		const n = Number(c.orders ?? 0);
		return {
			title: `Merged in ${c.from ?? 'another customer'}`,
			lines: n ? [n === 1 ? '1 order moved here' : `${n} orders moved here`] : []
		};
	}
	if (e.entity === 'credit') {
		const tax = Number(after(e, 'tax') ?? 0);
		const back = money(Number(after(e, 'money')), currency);
		const lines = [tax ? `${back} back, ${money(tax, currency)} of it tax` : `${back} back`];
		const reason = after(e, 'reason');
		if (reason) lines.push(String(reason));
		return { title: `Credit note ${after(e, 'number') ?? ''}`.trim(), lines };
	}
	if (e.entity === 'quote_link') {
		if (e.action === 'accepted')
			return { title: 'Quote accepted', lines: [`By ${after(e, 'name') ?? 'the customer'}`] };
		if (e.action === 'cancelled') return { title: 'Customer’s link stopped', lines: [] };
		return {
			title: 'Link made for the customer',
			lines: [`Works until ${dateTime(String(after(e, 'expires_at') ?? ''))}`]
		};
	}
	if (e.entity === 'payment') {
		const kind = after(e, 'kind') ?? before(e, 'kind');
		const what = kind === 'refund' ? 'Refund' : 'Payment';
		if (e.action === 'voided')
			return { title: `${what} voided`, lines: [money(Number(after(e, 'amount')), currency)] };
		if (e.action === 'deleted')
			return {
				title: 'Payment removed',
				lines: [
					paymentLine(before(e, 'amount'), before(e, 'method'), before(e, 'paid_on'), currency)
				]
			};
		const fee = (v: unknown) => (v === null ? 'not known' : money(Number(v), currency));
		if (e.action === 'changed')
			return {
				title: 'Payment fee changed',
				lines: [
					`${fee(before(e, 'fee'))} → ${fee(after(e, 'fee'))}, on ${money(Number(after(e, 'amount')), currency)}`
				]
			};
		const lines = [
			paymentLine(after(e, 'amount'), after(e, 'method'), after(e, 'paid_on'), currency)
		];
		const note = after(e, 'note');
		if (note) lines.push(String(note));
		if (after(e, 'fee') !== null) lines.push(`Fee: ${fee(after(e, 'fee'))}`);
		return { title: what, lines };
	}
	const item = String(after(e, 'item') ?? '');
	switch (e.action) {
		case 'created':
			return {
				title: 'Created',
				lines: [`Status: ${shown('status', after(e, 'status'), currency)}`]
			};
		case 'status': {
			const lines = [
				`${shown('status', before(e, 'status'), currency)} → ${shown('status', after(e, 'status'), currency)}`
			];
			const note = after(e, 'note');
			if (note) lines.push(String(note));
			const payBy = after(e, 'payment_due_on');
			if (payBy) lines.push(`Pay by: ${shown('payment_due_on', payBy, currency)}`);
			return { title: 'Status', lines };
		}
		case 'deleted':
			return { title: 'Deleted', lines: [] };
		case 'duplicated':
			return { title: 'Duplicated', lines: [`From order #${after(e, 'from')}`] };
		case 'details_refreshed':
			return {
				title: "Customer's details updated",
				lines: pairs(e)
					.filter(([f]) => DETAILS[f])
					.map(([f, [b, a]]) => `${DETAILS[f]}: ${b ?? 'none'} → ${a ?? 'none'}`)
			};
		case 'emailed':
			return { title: 'Emailed', lines: [`To ${after(e, 'to')}`] };
		case 'told_shipped':
			return { title: 'Told it has shipped', lines: [`To ${after(e, 'to')}`] };
		case 'told_pickup':
			return { title: 'Told it’s ready for pickup', lines: [`To ${after(e, 'to')}`] };
		case 'reminded':
			return { title: 'Reminded to pay', lines: [`To ${after(e, 'to')}`] };
		case 'print_linked':
			return { title: 'Print counted', lines: [`${item}: ${pieces(after(e, 'pieces'))}`] };
		case 'print_unlinked':
			return { title: 'Print removed', lines: [item] };
		case 'printed_by_hand':
			return {
				title: 'Marked printed',
				lines: [`${item}: ${before(e, 'printed_by_hand')} → ${pieces(after(e, 'printed_by_hand'))}`]
			};
		case 'stock_kept':
			return {
				title: 'Leftovers kept as stock',
				lines: [`${item}: ${pieces(after(e, 'pieces'))}`]
			};
		case 'stock_used':
			return { title: 'Taken from stock', lines: [`${item}: ${pieces(after(e, 'pieces'))}`] };
		case 'stock_returned':
			return { title: 'Put back in stock', lines: [`${item}: ${pieces(after(e, 'pieces'))}`] };
		default:
			return {
				title: 'Changed',
				lines: pairs(e)
					.map(([f, p]) => fieldLine(f, p, currency))
					.filter((l): l is string => l !== null)
			};
	}
}

/** Who made a change: the account, or what made it (Etsy). */
export function whoMade(e: HistoryEntry): string {
	if (e.actor_name) return e.actor_name;
	if (e.via) return e.via;
	return 'A removed account';
}
