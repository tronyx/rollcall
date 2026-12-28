// What the Customers list shows: which view a customer is in, whether they
// match a search, and in what order they come.
import type { Customer, CustomerTax, ExemptReason } from '#lib/api/types.ts';
import { dateOnly } from './format.ts';
import { addressLines } from './orders.ts';

export const CUSTOMER_VIEWS = [
	{ id: 'all', label: 'All' },
	{ id: 'owes', label: 'Owes money' },
	{ id: 'open', label: 'Open order' },
	{ id: 'archived', label: 'Archived' }
] as const;
export type CustomerView = (typeof CUSTOMER_VIEWS)[number]['id'];

export const CUSTOMER_SORTS = [
	{ id: 'name', label: 'Name' },
	{ id: 'last', label: 'Latest order' },
	{ id: 'owed', label: 'Most owed' }
] as const;
export type CustomerSort = (typeof CUSTOMER_SORTS)[number]['id'];

type Named = { name: string; kind?: 'person' | 'business' | null; company?: string | null };

/** What a customer goes by: a business by its name. */
export function customerName(c: Named): string {
	return (c.kind === 'business' && c.company) || c.name;
}

/** The person to deal with at a business, when one is named. */
export function contactOf(c: Named): string | null {
	return c.kind === 'business' && c.company && c.name !== c.company ? c.name : null;
}

/** Whether they owe anything, in any currency. */
export function owes(c: Customer): boolean {
	return Object.values(c.owed).some((v) => v > 0);
}

/** Archived customers are in Archived only; the others in the rest. */
export function inCustomerView(c: Customer, view: string): boolean {
	if (view === 'archived') return !!c.archived_at;
	if (c.archived_at) return false;
	if (view === 'owes') return owes(c);
	if (view === 'open') return c.open_orders > 0;
	return true;
}

/** Every word somewhere in their name, contact, notes or addresses. A word
 * of digits also matches a phone number written with spaces or dashes. */
export function customerMatches(c: Customer, q: string): boolean {
	const hay = [
		c.name,
		c.company,
		c.email,
		c.phone,
		c.notes,
		...(c.tags ?? []),
		...c.addresses.flatMap((a) => [a.label, ...addressLines(a)])
	]
		.filter(Boolean)
		.join(' ')
		.toLowerCase();
	const phone = (c.phone ?? '').replace(/\D/g, '');
	const digits = q.replace(/\D/g, '');
	// A number typed as "(555) 0142" is one phone search, not two words.
	if (digits.length >= 4 && /^[\d\s()+.-]+$/.test(q.trim())) return phone.includes(digits);
	return q
		.trim()
		.toLowerCase()
		.split(/\s+/)
		.filter(Boolean)
		.every((w) => hay.includes(w));
}

/** Tags as typed, with commas between: trimmed, each once whatever its case. */
export function splitTags(text: string): string[] {
	const out: string[] = [];
	for (const t of text.split(',').map((t) => t.trim()))
		if (t && !out.some((o) => o.toLowerCase() === t.toLowerCase())) out.push(t);
	return out;
}

/** Whether a customer has a tag, whatever its case. */
export function hasTag(c: Pick<Customer, 'tags'>, tag: string): boolean {
	return (c.tags ?? []).some((t) => t.toLowerCase() === tag.toLowerCase());
}

/** Every tag in use, once whatever its case, with how many have it. */
export function allTags(list: Pick<Customer, 'tags'>[]): { tag: string; count: number }[] {
	const seen = new Map<string, { tag: string; count: number }>();
	for (const c of list)
		for (const t of c.tags ?? []) {
			const k = t.toLowerCase();
			const had = seen.get(k);
			if (had) had.count++;
			else seen.set(k, { tag: t, count: 1 });
		}
	return [...seen.values()].sort((a, b) =>
		a.tag.localeCompare(b.tag, undefined, { sensitivity: 'base' })
	);
}

function owedTotal(c: Customer): number {
	return Object.values(c.owed).reduce((n, v) => n + v, 0);
}

export function sortCustomers(list: Customer[], sort: CustomerSort): Customer[] {
	const byName = (a: Customer, b: Customer) =>
		customerName(a).localeCompare(customerName(b), undefined, { sensitivity: 'base' });
	return [...list].sort((a, b) => {
		if (sort === 'last') {
			const x = a.last_ordered_on ?? '';
			const y = b.last_ordered_on ?? '';
			if (x !== y) return x < y ? 1 : -1;
		}
		if (sort === 'owed') {
			const d = owedTotal(b) - owedTotal(a);
			if (d) return d;
		}
		return byName(a, b);
	});
}

/** Why a customer is tax exempt, in words. */
export const EXEMPT_REASONS: { value: ExemptReason; label: string }[] = [
	{ value: 'resale', label: 'Buys to resell' },
	{ value: 'nonprofit', label: 'A charity' },
	{ value: 'government', label: 'A school or government' },
	{ value: 'other', label: 'Other' }
];

/** A customer who pays tax and has no tax ID. */
export function blankTax(): CustomerTax {
	return {
		status: 'taxable',
		exempt_reason: null,
		exempt_region: null,
		exempt_certificate: null,
		exempt_until: null,
		tax_id: null
	};
}

/** The tax as it's sent: empty fields as nothing, an exemption only for an exempt customer. */
export function cleanTax(t: CustomerTax): CustomerTax {
	const v = (s: string | null | undefined) => s?.trim() || null;
	const out = { ...blankTax(), status: t.status, tax_id: v(t.tax_id) };
	if (t.status !== 'exempt') return out;
	return {
		...out,
		exempt_reason: t.exempt_reason ?? null,
		exempt_region: v(t.exempt_region),
		exempt_certificate: v(t.exempt_certificate),
		exempt_until: v(t.exempt_until)
	};
}

/** Their tax in a line, such as "Tax exempt: buys to resell, in TX"; null when there's nothing to say. */
export function taxText(t: CustomerTax): string | null {
	const id = t.tax_id ? `Tax ID ${t.tax_id}` : null;
	if (t.status === 'reverse_charge') return ['Reverse charge', id].filter(Boolean).join(' · ');
	if (t.status !== 'exempt') return id;
	const why = EXEMPT_REASONS.find((r) => r.value === t.exempt_reason)?.label ?? 'Exempt';
	const parts = [
		why.charAt(0).toLowerCase() + why.slice(1),
		t.exempt_region && `in ${t.exempt_region}`,
		t.exempt_certificate && `certificate ${t.exempt_certificate}`,
		t.exempt_until && `until ${dateOnly(t.exempt_until)}`
	].filter(Boolean);
	return [`Tax exempt: ${parts.join(', ')}`, id].filter(Boolean).join(' · ');
}
