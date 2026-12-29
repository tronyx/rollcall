// A credit note: some of an order taken back, as its page and its PDF both
// show it. Its amounts come from the server, worked out on the order's
// copied rate; this only says them.
import type { Credit, Order, Payment } from '#lib/api/types.ts';
import { pct, type TaxLine } from '#lib/util/invoiceTax.ts';
import { invoiceNumber } from '#lib/util/invoicePdf.ts';
import { orderName } from '#lib/util/orders.ts';

export type CreditLine = { label: string; quantity: number | null; amount: number };

export type CreditNoteParts = {
	/** "Credit note CN-1". */
	title: string;
	/** "For invoice 7 · Order #12". */
	against: string;
	lines: CreditLine[];
	/** What came back of the prices and shipping. */
	subtotal: number;
	/** Tax given back on top. */
	added: TaxLine[];
	/** Tax inside what came back, said but not added. */
	included: TaxLine[];
	/** What the customer gets back. */
	total: number;
	/** The refund that paid it back. */
	refund: Payment | null;
};

type Credited = Pick<
	Order,
	'number' | 'status' | 'tax_mode' | 'tax_details' | 'items' | 'payments' | 'shipping'
> & { invoice_number?: number | null; credits?: Credit[] };

/** "CN-1". */
export function creditNumber(c: Pick<Credit, 'number'>): string {
	return `CN-${c.number}`;
}

/** "Credit note CN-1.pdf". */
export function creditFileName(c: Pick<Credit, 'number'>): string {
	return `Credit note ${creditNumber(c)}.pdf`;
}

export function creditNote(order: Credited, c: Credit): CreditNoteParts {
	const lines: CreditLine[] = c.items.map((i) => ({
		label: order.items.find((x) => x.id === i.item_id)?.description ?? 'Item',
		quantity: i.quantity,
		amount: i.charged
	}));
	if (c.shipping > 0) lines.push({ label: 'Shipping', quantity: null, amount: c.shipping });
	// An amount for no item in particular: what's not in a line above.
	const listed = lines.reduce((s, l) => s + l.amount, 0);
	const rest = Math.round((c.charged - listed) * 100) / 100;
	if (rest > 0) lines.push({ label: 'Credit', quantity: null, amount: rest });

	const d = order.tax_mode === 'rate' ? order.tax_details : null;
	let taxes: TaxLine[] = [];
	if (c.tax > 0) {
		if (d && d.round_each && c.taxes.length > 1)
			taxes = c.taxes.map((t) => ({ label: `${t.name} (${pct(t.rate)})`, amount: t.tax_amount }));
		else if (d) taxes = [{ label: `${d.label} (${pct(d.total_rate)})`, amount: c.tax }];
		else taxes = [{ label: c.tax_estimated ? 'Tax (estimated)' : 'Tax', amount: c.tax }];
	}
	const inside = !!d?.prices_include;
	const against = order.invoice_number
		? `For invoice ${invoiceNumber(order)} · Order ${orderName(order)}`
		: `For order ${orderName(order)}`;
	return {
		title: `Credit note ${creditNumber(c)}`,
		against,
		lines,
		subtotal: c.charged,
		added: inside ? [] : taxes,
		included: inside ? taxes.map((t) => ({ ...t, label: `Includes ${t.label}` })) : [],
		total: c.money,
		refund: order.payments.find((p) => p.id === c.refund_id) ?? null
	};
}

/** What's left to take back: how many of each item, and the shipping. */
export function creditLeft(order: Credited): { items: Map<string, number>; shipping: boolean } {
	const items = new Map(order.items.map((i) => [i.id, i.quantity]));
	let shipping = order.shipping > 0;
	for (const c of order.credits ?? []) {
		for (const i of c.items) items.set(i.item_id, (items.get(i.item_id) ?? 0) - i.quantity);
		if (c.shipping > 0) shipping = false;
	}
	return { items, shipping };
}
