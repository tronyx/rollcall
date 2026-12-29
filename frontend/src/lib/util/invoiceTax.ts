// How an invoice or quote words its tax: the lines it adds, the tax inside
// its prices, why it has none, and the seller's tax ID. The invoice page and
// its PDF both use it, so the two agree.
import type { Order, TaxSettings } from '#lib/api/types.ts';
import { dateOnly, localToday } from '#lib/util/format.ts';
import { UNTAXED_REASONS } from '#lib/util/orders.ts';

export type TaxLine = { label: string; amount: number };

export type TaxWording = {
	/** Between the shipping and the total: tax added on top. */
	added: TaxLine[];
	/** After the total: the tax inside the prices, and the total without it. */
	included: TaxLine[];
	/** Said under the totals. */
	notes: string[];
	/** The items the tax leaves out, by id, marked "No tax". */
	untaxedItems: Set<string>;
	/** The seller's tax ID, as "VAT number: GB123456789". */
	sellerId: string | null;
	/** In place of "Invoice": "Tax invoice" in Australia, once there's an ABN. */
	title: string | null;
};

export const pct = (n: number) => `${+Number(n).toFixed(6)}%`;

/** The reason's words, from its first letter down: "bought to resell". */
function reasonText(reason: string): string {
	const label = UNTAXED_REASONS.find((r) => r.value === reason)?.label ?? reason;
	return label.charAt(0).toLowerCase() + label.slice(1);
}

type Wordable = Pick<
	Order,
	| 'status'
	| 'source'
	| 'tax'
	| 'tax_included'
	| 'tax_mode'
	| 'tax_collected_by'
	| 'tax_details'
	| 'before_tax'
	| 'updated_at'
> & { customer_details?: { tax_id?: string | null } | null } & {
	items: Pick<Order['items'][number], 'id' | 'taxable'>[];
};

export function invoiceTax(order: Wordable, settings: TaxSettings | null): TaxWording {
	const d = order.tax_details ?? null;
	const out: TaxWording = {
		added: [],
		included: [],
		notes: [],
		untaxedItems: new Set(),
		sellerId: null,
		title: null
	};
	// Collected by a marketplace, the invoice says so.
	const by =
		order.tax_collected_by === 'marketplace'
			? `, collected by ${order.source || 'the marketplace'}`
			: '';

	if (order.tax_mode === 'rate' && d) {
		const lines: TaxLine[] =
			d.round_each && d.parts.length > 1
				? d.parts.map((p) => ({ label: `${p.name} (${pct(p.rate)})`, amount: p.tax_amount }))
				: [
						{
							label: `${d.label} (${pct(d.total_rate)})`,
							amount: (order.tax ?? 0) + (order.tax_included ?? 0)
						}
					];
		if (d.prices_include) {
			out.included = [
				...lines.map((l) => ({ label: `Includes ${l.label}${by}`, amount: l.amount })),
				{ label: `Total before ${d.label}`, amount: order.before_tax }
			];
		} else {
			out.added = lines.map((l) => ({ label: l.label + by, amount: l.amount }));
		}
		for (const i of order.items) if (i.taxable === false) out.untaxedItems.add(i.id);
		if (order.status === 'quote') {
			const on = dateOnly(localToday(new Date(order.updated_at)));
			out.notes.push(`Tax worked out with the rates on ${on}. It may change.`);
		}
	} else if (order.tax_mode === 'untaxed' && d?.untaxed_reason) {
		const reason = d.untaxed_reason;
		const note = d.untaxed_note ? ` (${d.untaxed_note})` : '';
		if (reason === 'resale' || reason === 'exempt_buyer')
			out.notes.push(`Tax exempt: ${reasonText(reason)}${note}`);
		else if (reason === 'reverse_charge')
			out.notes.push(`Reverse charge: the customer accounts for the VAT.${note}`);
		else if (reason === 'other') out.notes.push(`No tax: ${d.untaxed_note ?? 'see note'}`);
		// Not registered, it says nothing about tax at all.
		else if (reason !== 'not_registered') out.notes.push(`No tax: ${reasonText(reason)}${note}`);
		// Sold to a business that accounts for the VAT: both numbers.
		const theirs = order.customer_details?.tax_id;
		if (theirs && (reason === 'reverse_charge' || reason === 'eu_business'))
			out.notes.push(`Customer's VAT number: ${theirs}`);
	} else if (order.tax) {
		out.added = [{ label: by ? `Sales tax${by}` : 'Tax', amount: order.tax }];
	}

	// The tax ID the order kept, else the shop's, while it works tax out.
	const id = d?.seller_tax_id || (settings?.enabled ? settings.tax_id : null);
	const registered = order.tax_mode !== 'untaxed' || d?.untaxed_reason !== 'not_registered';
	if (id && registered) {
		out.sellerId = `${settings?.tax_id_label || 'Tax ID'}: ${id}`;
		if (settings?.country === 'AU' && order.status !== 'quote') out.title = 'Tax invoice';
	}
	return out;
}
