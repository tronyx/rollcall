import type {
	Address,
	DeliveryMethod,
	NewAddress,
	NewOrder,
	Order,
	OrderLine,
	OrderSort,
	OrderStatus,
	OrderView,
	PaymentMethod,
	TaxChoice,
	UntaxedReason
} from '#lib/api/types.ts';
import { countryName } from '#lib/util/countries.ts';
import { localToday, money } from '#lib/util/format.ts';

export { localToday };

/** The statuses in the order an order goes through them. */
export const STATUSES: { value: OrderStatus; label: string; badge: string }[] = [
	{
		value: 'quote',
		label: 'Quote',
		badge: 'bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-200'
	},
	{
		value: 'confirmed',
		label: 'Confirmed',
		badge: 'bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-200'
	},
	{
		value: 'printing',
		label: 'Printing',
		badge: 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-200'
	},
	{
		value: 'assembling',
		label: 'Assembling',
		badge: 'bg-lime-100 text-lime-800 dark:bg-lime-950 dark:text-lime-200'
	},
	{
		value: 'ready',
		label: 'Ready',
		badge: 'bg-violet-100 text-violet-800 dark:bg-violet-950 dark:text-violet-200'
	},
	{
		value: 'pickup',
		label: 'Pending pickup',
		// Not orange: every maker theme turns orange into its accent, which
		// made this look like Completed, Shipped or Ready.
		badge: 'bg-fuchsia-100 text-fuchsia-800 dark:bg-fuchsia-950 dark:text-fuchsia-200'
	},
	{
		value: 'delivery',
		label: 'Pending delivery',
		badge: 'bg-indigo-100 text-indigo-800 dark:bg-indigo-950 dark:text-indigo-200'
	},
	{
		value: 'shipped',
		label: 'Shipped',
		badge: 'bg-teal-100 text-teal-800 dark:bg-teal-950 dark:text-teal-200'
	},
	{
		value: 'completed',
		label: 'Completed',
		badge: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200'
	},
	{
		value: 'cancelled',
		label: 'Cancelled',
		badge: 'bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-200'
	}
];

export function statusOf(s: OrderStatus) {
	return STATUSES.find((x) => x.value === s) ?? STATUSES[0];
}

/** How an order can reach its customer, as the order form offers them. */
export const DELIVERY_METHODS: { value: DeliveryMethod; label: string }[] = [
	{ value: 'ship', label: 'Ship' },
	{ value: 'pickup', label: 'Pickup' },
	{ value: 'delivery', label: 'Delivery' }
];

/** Orders still being made or waiting to reach the customer: the Open tab. */
export const OPEN_STATUSES: OrderStatus[] = [
	'confirmed',
	'printing',
	'assembling',
	'ready',
	'pickup',
	'delivery'
];

/** The tabs of the Orders page; the server decides which orders each has
 * (`OrderView`). */
export const VIEWS: { id: OrderView; label: string }[] = [
	{ id: 'to_print', label: 'To print' },
	{ id: 'printing', label: 'Printing' },
	{ id: 'to_send', label: 'To send' },
	{ id: 'unpaid', label: 'Unpaid' },
	{ id: 'quotes', label: 'Quotes' },
	{ id: 'done', label: 'Shipped and done' },
	{ id: 'cancelled', label: 'Cancelled' },
	{ id: 'all', label: 'All' },
	// Archived orders show only here.
	{ id: 'archived', label: 'Archived' }
];

/** The tab the Orders page opens on. */
export const FIRST_VIEW: OrderView = 'to_print';

/** The orders' sort choices; the first is the default. */
export const SORTS: { id: OrderSort; label: string }[] = [
	{ id: 'due', label: 'Due first' },
	{ id: 'newest', label: 'Newest' },
	{ id: 'number', label: 'Number' },
	{ id: 'customer', label: 'Customer' }
];

/**
 * The next step for an order, as a button: confirm a quote, start
 * printing, and so on. A ready order goes the way it reaches its customer:
 * shipped, waiting for pickup or waiting to be dropped off. None once it's
 * done or cancelled.
 */
export function nextStep(
	o: Pick<Order, 'status' | 'delivery_method'>
): { status: OrderStatus; label: string } | null {
	switch (o.status) {
		case 'quote':
			return { status: 'confirmed', label: 'Confirm Order' };
		case 'confirmed':
			return { status: 'printing', label: 'Start Printing' };
		case 'printing':
		case 'assembling':
			return { status: 'ready', label: 'Mark Ready' };
		case 'ready':
			switch (o.delivery_method) {
				case 'pickup':
					return { status: 'pickup', label: 'Ready for Pickup' };
				case 'delivery':
					return { status: 'delivery', label: 'Ready for Delivery' };
				default:
					return { status: 'shipped', label: 'Mark Shipped' };
			}
		case 'pickup':
			return { status: 'completed', label: 'Mark Picked Up' };
		case 'delivery':
			return { status: 'completed', label: 'Mark Delivered' };
		case 'shipped':
			return { status: 'completed', label: 'Mark Completed' };
		default:
			return null;
	}
}

/**
 * The other way on: from Printing, putting its printed parts together
 * before it's ready.
 */
export function otherStep(o: Pick<Order, 'status'>): { status: OrderStatus; label: string } | null {
	return o.status === 'printing' ? { status: 'assembling', label: 'Start Assembling' } : null;
}

/** Every piece of it is printed, and there is something to print. */
export function allPrinted(o: Pick<Order, 'pieces' | 'printed'>): boolean {
	return o.pieces > 0 && o.printed >= o.pieces;
}

/**
 * The next step to offer on the order's page: as `nextStep`, but a
 * confirmed order that is all printed goes straight to Ready.
 */
export function nextAction(
	o: Pick<Order, 'status' | 'delivery_method' | 'pieces' | 'printed'>
): ReturnType<typeof nextStep> {
	return nextStep(o.status === 'confirmed' && allPrinted(o) ? { ...o, status: 'printing' } : o);
}

/** The other way on, offered beside `nextAction`. */
export function otherAction(
	o: Pick<Order, 'status' | 'pieces' | 'printed'>
): ReturnType<typeof otherStep> {
	return otherStep(o.status === 'confirmed' && allPrinted(o) ? { status: 'printing' } : o);
}

export interface OrderStep {
	status: OrderStatus;
	label: string;
	at: 'done' | 'now' | 'next';
}

/**
 * The steps an order goes through, and which it's at. Quote and Assembling
 * are steps only while it's at them; a cancelled order has none.
 */
export function orderSteps(o: Pick<Order, 'status' | 'delivery_method'>): OrderStep[] {
	if (o.status === 'cancelled') return [];
	// How it leaves: where it is now, else how it's to be delivered.
	const leaves: OrderStatus =
		o.status === 'shipped' || o.status === 'pickup' || o.status === 'delivery'
			? o.status
			: o.delivery_method === 'ship'
				? 'shipped'
				: o.delivery_method;
	const path: OrderStatus[] = [
		...(o.status === 'quote' ? (['quote'] as const) : []),
		'confirmed',
		'printing',
		...(o.status === 'assembling' ? (['assembling'] as const) : []),
		'ready',
		leaves,
		'completed'
	];
	const now = path.indexOf(o.status);
	return path.map((status, n) => ({
		status,
		label: statusOf(status).label,
		at: n < now || o.status === 'completed' ? 'done' : n === now ? 'now' : 'next'
	}));
}

/** The payments and refunds an invoice lists: those not voided. */
export function paymentsOn(o: Pick<Order, 'payments'>): Order['payments'] {
	return o.payments.filter((p) => !p.voided_at);
}

/** "#12". */
export function orderName(o: Pick<Order, 'number'>): string {
	return `#${o.number}`;
}

/**
 * Whether it's due before today and still to be made, sent or dropped off.
 * One waiting for its customer to pick it up isn't late.
 */
export function overdue(o: Pick<Order, 'due_date' | 'status'>, today = new Date()): boolean {
	if (
		!o.due_date ||
		!['confirmed', 'printing', 'assembling', 'ready', 'delivery'].includes(o.status)
	)
		return false;
	// Today on this browser's calendar: in UTC, late in the evening in
	// the Americas is already tomorrow.
	return o.due_date < localToday(today);
}

/** Whether something is still to pay on it after the date to pay it by. */
export function paymentLate(
	o: Pick<Order, 'payment_due_on' | 'balance' | 'status'>,
	today = new Date()
): boolean {
	return (
		!!o.payment_due_on &&
		o.balance > 0 &&
		o.status !== 'quote' &&
		o.status !== 'cancelled' &&
		o.payment_due_on < localToday(today)
	);
}

/** Whether a quote is past the last day its prices hold. */
export function quoteExpired(
	o: Pick<Order, 'valid_until' | 'status'>,
	today = new Date()
): boolean {
	return o.status === 'quote' && !!o.valid_until && o.valid_until < localToday(today);
}

/** Whether a quote's customer accepted it, and it's yours to confirm. */
export function quoteAccepted(o: Pick<Order, 'quote_accepted_at' | 'status'>): boolean {
	return o.status === 'quote' && !!o.quote_accepted_at;
}

/** What a deposit comes to on an order of `total`, before it's saved. */
export function depositOn(d: NewOrder['deposit'], total: number): number {
	const asked = d?.pct != null ? Math.round(total * d.pct) / 100 : (d?.fixed ?? 0);
	return Math.max(0, Math.min(asked, total));
}

/** An empty order to fill in. */
export function blankOrder(currency: string): NewOrder {
	return {
		customer_id: null,
		address_id: null,
		billing_address_id: null,
		status: 'quote',
		source: '',
		external_ref: '',
		currency,
		discount: 0,
		shipping: 0,
		tax: 0,
		ordered_on: localToday(),
		due_date: null,
		payment_due_on: null,
		valid_until: null,
		deposit: null,
		delivery_method: 'ship',
		carrier: '',
		tracking: '',
		notes: '',
		invoice_note: '',
		items: [{ id: null, description: '', quantity: 1, plates: 1, unit_price: 0 }]
	};
}

/** What the order form starts from for an order that exists. */
export function toDraft(o: Order): NewOrder {
	return {
		customer_id: o.customer_id,
		address_id: o.address_id,
		billing_address_id: o.billing_address_id ?? null,
		status: o.status,
		source: o.source ?? '',
		external_ref: o.external_ref ?? '',
		currency: o.currency,
		discount: o.discount,
		shipping: o.shipping,
		tax: o.tax,
		tax_details: taxChoiceOf(o),
		ordered_on: o.ordered_on,
		due_date: o.due_date,
		payment_due_on: o.payment_due_on ?? null,
		valid_until: o.valid_until ?? null,
		deposit: !o.deposit
			? null
			: o.deposit.pct != null
				? { pct: o.deposit.pct }
				: { fixed: o.deposit.fixed },
		delivery_method: o.delivery_method,
		carrier: o.carrier ?? '',
		tracking: o.tracking ?? '',
		notes: o.notes ?? '',
		invoice_note: o.invoice_note ?? '',
		// The order this was made from: a save is refused if it's changed since.
		version: o.version,
		items: o.items.map((i) => ({
			id: i.id,
			description: i.description,
			sku: i.sku ?? '',
			product_option_id: i.product_option_id ?? null,
			model_id: i.model_id,
			filament_id: i.filament_id,
			quantity: i.quantity,
			plates: i.plates,
			unit_price: i.unit_price,
			notes: i.notes ?? '',
			taxable: i.taxable
		}))
	};
}

/**
 * How a saved order's form sets its tax: worked out again from the order's
 * own copy of its rate, no tax for the reason it has, or (null) the typed
 * amount, as before tax was turned on.
 */
export function taxChoiceOf(o: Pick<Order, 'tax_mode' | 'tax_details'>): TaxChoice | null {
	if (o.tax_mode === 'rate') return { mode: 'rate' };
	if (o.tax_mode === 'untaxed')
		return {
			mode: 'untaxed',
			untaxed_reason: o.tax_details?.untaxed_reason ?? null,
			untaxed_note: o.tax_details?.untaxed_note ?? null
		};
	return null;
}

/** Whether the form's tax is worked out on the server rather than typed. */
export function taxWorkedOut(d: NewOrder): boolean {
	const mode = d.tax_details?.mode;
	return mode === 'rate' || mode === 'untaxed';
}

/** A rate as a list names it: "Austin, TX · 8.25%". */
export function rateText(r: { name: string; total: number }): string {
	return `${r.name} · ${+Number(r.total).toFixed(6)}%`;
}

/** Why an order has no tax, as the form offers them. */
export const UNTAXED_REASONS: { value: UntaxedReason; label: string }[] = [
	{ value: 'resale', label: 'Bought to resell' },
	{ value: 'exempt_buyer', label: 'Charity, school or government' },
	{ value: 'not_registered_there', label: "Sent where I'm not registered for tax" },
	{ value: 'not_registered', label: "I'm not registered for tax" },
	{ value: 'export', label: 'Export' },
	{ value: 'eu_business', label: 'Business in another EU country' },
	{ value: 'reverse_charge', label: 'Reverse charge' },
	{ value: 'other', label: 'Other (say why)' }
];

/** The items' prices added up, then the discount, shipping and tax: as the server works it out. */
export function totals(d: NewOrder): { subtotal: number; total: number } {
	const cents = (n: number) => Math.round((Number(n) || 0) * 100);
	const subtotal =
		(d.items ?? []).reduce(
			(sum, i) => sum + cents(i.unit_price ?? 0) * (Number(i.quantity) || 0),
			0
		) / 100;
	const total =
		(cents(subtotal) - cents(d.discount ?? 0) + cents(d.shipping ?? 0) + cents(d.tax ?? 0)) / 100;
	return { subtotal, total };
}

/** Whether the discount is more than the whole order, shipping and tax included: the server refuses it. */
export function discountTooBig(d: NewOrder): boolean {
	// Worked out, the tax isn't known here: the discount is at most the
	// items and shipping.
	if (taxWorkedOut(d)) return totals({ ...d, tax: 0 }).total < 0;
	return totals(d).total < 0;
}

/** An address as it goes on a label: who it's for, the street, then town, region and code. */
export function addressLines(
	a: Pick<
		Address,
		'recipient' | 'line1' | 'line2' | 'city' | 'region' | 'postal_code' | 'country'
	> & {
		country_code?: string | null;
	},
	name?: string | null
): string[] {
	const country = a.country || (a.country_code ? countryName(a.country_code) : '');
	const town = [a.city, [a.region, a.postal_code].filter(Boolean).join(' ')]
		.filter(Boolean)
		.join(', ');
	return [a.recipient || name || '', a.line1, a.line2 ?? '', town, country].filter(
		(l) => l.trim() !== ''
	);
}

/** An empty address to fill in. */
export function blankAddress(): NewAddress {
	return {
		label: '',
		recipient: '',
		line1: '',
		line2: '',
		city: '',
		region: '',
		postal_code: '',
		country: '',
		country_code: ''
	};
}

/** What paying `amount` this way adds, to the cent; 0 without a surcharge. */
export function surchargeOn(
	m: Pick<PaymentMethod, 'surcharge_pct' | 'surcharge_flat'>,
	amount: number
): number {
	if (amount <= 0) return 0;
	const add = (amount * Number(m.surcharge_pct)) / 100 + Number(m.surcharge_flat);
	return Math.round(add * 100) / 100;
}

/** "3% + $0.30 surcharge", or "" without one. */
export function surchargeText(
	m: Pick<PaymentMethod, 'surcharge_pct' | 'surcharge_flat'>,
	currency: string
): string {
	const parts: string[] = [];
	if (Number(m.surcharge_pct)) parts.push(`${Number(m.surcharge_pct)}%`);
	if (Number(m.surcharge_flat)) parts.push(money(Number(m.surcharge_flat), currency));
	return parts.length ? `${parts.join(' + ')} surcharge` : '';
}

/** What being paid this way costs the seller, as "2.9% + $0.30 fee". */
export function feeText(m: Pick<PaymentMethod, 'fee_pct' | 'fee_flat'>, currency: string): string {
	const parts: string[] = [];
	if (Number(m.fee_pct)) parts.push(`${Number(m.fee_pct)}%`);
	if (Number(m.fee_flat)) parts.push(money(Number(m.fee_flat), currency));
	return parts.length ? `${parts.join(' + ')} fee` : '';
}

/** The fee the server gives a payment made by the method of this name, or
 * null when it has none. */
export function usualFee(methods: PaymentMethod[], name: string, amount: number): number | null {
	const n = name.trim().toLowerCase();
	const m = methods.find((x) => x.name.toLowerCase() === n);
	if (!m || !(amount > 0)) return null;
	const fee = (amount * (Number(m.fee_pct) || 0)) / 100 + (Number(m.fee_flat) || 0);
	return Math.min(amount, Math.round(fee * 100 + 1e-7) / 100) || null;
}

/** A number typed in a form, or null when it's empty. */
export function typedNumber(v: number | string | null | undefined): number | null {
	return v === '' || v === null || v === undefined ? null : Number(v);
}

/**
 * What an item is called, for counting alike items together: lower case,
 * single spaces, and the last word without a plural "s", so "Dice towers"
 * and "dice tower" are one.
 */
export function itemKey(description: string): string {
	const words = description.trim().toLowerCase().split(/\s+/).filter(Boolean);
	const last = words.pop() ?? '';
	const one = /[^aeiou]ies$/.test(last)
		? last.slice(0, -3) + 'y'
		: /(ss|x|ch|sh|zz)es$/.test(last)
			? last.slice(0, -2)
			: /[^s]s$/.test(last)
				? last.slice(0, -1)
				: last;
	return [...words, one].join(' ');
}

/**
 * How many plates a model's sliced 3MF prints it on, to fill in an item's
 * plates: null without one, or when its 3MFs don't agree.
 */
export function slicedPlates(files: { plates: unknown[] }[]): number | null {
	const counts = new Set(files.map((f) => f.plates.length).filter((n) => n > 0));
	return counts.size === 1 ? [...counts][0] : null;
}

/**
 * For an item printed one plate at a time, how many plates are printed of
 * the ones its pieces need (leaving out pieces marked printed by hand), as
 * "4 of 12 plates printed". Null for a piece of one plate, or when no
 * plates are needed.
 */
export function platesDone(
	item: Pick<OrderLine, 'plates' | 'plates_printed' | 'quantity' | 'printed_by_hand'>
): string | null {
	if (item.plates <= 1) return null;
	const need = item.plates * Math.max(0, item.quantity - item.printed_by_hand);
	if (need === 0) return null;
	return `${Math.min(item.plates_printed, need)} of ${need} plates printed`;
}
