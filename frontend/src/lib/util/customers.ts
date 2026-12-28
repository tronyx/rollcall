// What the Customers list shows: which view a customer is in, whether they
// match a search, and in what order they come.
import type { Customer } from '#lib/api/types.ts';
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
