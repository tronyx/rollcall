// The subject and message of an emailed invoice or quote, with the order's
// details filled in.
import type { Customer, InvoiceSettings, Order } from '#lib/api/types.ts';
import { money } from '#lib/util/format.ts';
import { invoiceDue, invoiceKind, invoiceNumber } from '#lib/util/invoicePdf.ts';

export const DEFAULT_SUBJECT = '{Kind} {number} from {business}';
export const DEFAULT_MESSAGE =
	'Hi {customer},\n\nYour {kind} {number} is attached. The amount due is {due}.\n\nThank you!\n{business}';

/** What the placeholders stand for, as listed in Settings. */
export const PLACEHOLDERS = [
	['{Kind}', 'Invoice or Quote ({kind} in lower case)'],
	['{number}', "the invoice's number, such as 7, or a quote's order number, such as #12"],
	['{customer}', "the customer's name"],
	['{business}', 'your business name'],
	['{total}', "the order's total"],
	['{due}', 'what is left to pay']
] as const;

/** Who an email greets: a person by their first name, the person at a
 * business the same way, or the business when no one is named there. */
function greeted(c: Parameters<typeof fillTemplate>[2]): string {
	if (!c) return '';
	if (c.kind === 'business' && c.company && c.name === c.company) return c.company;
	return c.name.split(' ')[0] ?? '';
}

/** `template` with the order's details in place of the placeholders. */
export function fillTemplate(
	template: string,
	order: Order,
	customer: (Pick<Customer, 'name'> & Partial<Pick<Customer, 'kind' | 'company'>>) | null,
	brand: Pick<InvoiceSettings, 'business_name'>
): string {
	const kind = invoiceKind(order);
	const values: Record<string, string> = {
		Kind: kind,
		kind: kind.toLowerCase(),
		number: invoiceNumber(order),
		customer: greeted(customer),
		business: brand.business_name ?? '',
		total: money(order.total, order.currency),
		due: money(Math.max(0, invoiceDue(order)), order.currency)
	};
	return (
		template
			.replace(/\{(\w+)\}/g, (all, key: string) => values[key] ?? all)
			// A placeholder left empty leaves no stray words behind it.
			.replace(/ from $/gm, '')
			.replace(/^Hi ,/m, 'Hi,')
			.replace(/[ \t]+$/gm, '')
			.trim()
	);
}
