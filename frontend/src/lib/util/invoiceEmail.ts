// The subject and message of an emailed invoice or quote, with the order's
// details filled in.
import type {
	Customer,
	EmailKind,
	InvoiceEmailSettings,
	InvoiceSettings,
	Order,
	PaymentMethod
} from '#lib/api/types.ts';
import { money } from '#lib/util/format.ts';
import { orderName } from '#lib/util/orders.ts';
import {
	emailPayLink,
	invoiceDeposit,
	invoiceDue,
	invoiceKind,
	invoiceNumber,
	invoicePayBy,
	quoteValidUntil
} from '#lib/util/invoicePdf.ts';

export const DEFAULT_SUBJECT = '{Kind} {number} from {business}';
export const DEFAULT_MESSAGE =
	'Hi {customer},\n\nYour {kind} {number} is attached. The amount due is {due}.\nThis quote is valid until {valid_until}.\nTo start, please pay a deposit of {deposit}.\nPlease pay by {pay_by}.\nPay online: {pay_link}\n\nThank you!\n{business}';
export const DEFAULT_REMINDER_SUBJECT = 'Reminder: {kind} {number} from {business}';
export const DEFAULT_REMINDER =
	'Hi {customer},\n\nThis is a reminder that {due} is still to pay on {kind} {number}, which is attached.\nThe date to pay by: {pay_by}.\nPay online: {pay_link}\n\nIf you have just paid, thank you, and please ignore this.\n{business}';
export const DEFAULT_SHIPPED_SUBJECT = 'Your order {order} has shipped';
export const DEFAULT_SHIPPED =
	'Hi {customer},\n\nYour order {order} is on its way.\nCarrier: {carrier}\nTracking number: {tracking}\n\nThank you!\n{business}';
export const DEFAULT_PICKUP_SUBJECT = 'Your order {order} is ready for pickup';
export const DEFAULT_PICKUP =
	'Hi {customer},\n\nYour order {order} is ready to pick up.\n\nThank you!\n{business}';

/** The subject and message an email starts from: yours, or else the usual. */
export function emailTemplate(
	kind: EmailKind,
	s: InvoiceEmailSettings
): { subject: string; message: string } {
	switch (kind) {
		case 'reminder':
			return {
				subject: s.reminder_subject || DEFAULT_REMINDER_SUBJECT,
				message: s.reminder_message || DEFAULT_REMINDER
			};
		case 'shipped':
			return {
				subject: s.shipped_subject || DEFAULT_SHIPPED_SUBJECT,
				message: s.shipped_message || DEFAULT_SHIPPED
			};
		case 'pickup':
			return {
				subject: s.pickup_subject || DEFAULT_PICKUP_SUBJECT,
				message: s.pickup_message || DEFAULT_PICKUP
			};
		default:
			return { subject: s.subject || DEFAULT_SUBJECT, message: s.message || DEFAULT_MESSAGE };
	}
}

/** What the placeholders stand for, as listed in Settings. */
export const PLACEHOLDERS = [
	['{Kind}', 'Invoice or Quote ({kind} in lower case)'],
	['{number}', "the invoice's number, such as 7, or a quote's order number, such as #12"],
	['{order}', "the order's number, such as #12"],
	['{customer}', "the customer's name"],
	['{business}', 'your business name'],
	['{total}', "the order's total"],
	['{due}', 'what is left to pay'],
	['{deposit}', 'what is left of the deposit; a line with it is left out when there is none'],
	['{valid_until}', 'the last day a quote holds; a line with it is left out when there is none'],
	['{pay_by}', 'the date to pay by; a line with it is left out when there is none'],
	[
		'{pay_link}',
		'the link to pay with, from your payment methods; a line with it is left out when there is none'
	],
	['{carrier}', 'who it ships with; a line with it is left out when there is none'],
	['{tracking}', 'its tracking number; a line with it is left out when there is none']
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
	brand: Pick<InvoiceSettings, 'business_name'>,
	methods: PaymentMethod[] = []
): string {
	const kind = invoiceKind(order);
	const values: Record<string, string> = {
		Kind: kind,
		kind: kind.toLowerCase(),
		number: invoiceNumber(order),
		order: orderName(order),
		customer: greeted(customer),
		business: brand.business_name ?? '',
		total: money(order.total, order.currency),
		due: money(Math.max(0, invoiceDue(order)), order.currency)
	};
	const deposit = invoiceDeposit(order);
	values.pay_by = invoicePayBy(order);
	values.valid_until = quoteValidUntil(order);
	values.deposit = deposit ? money(deposit.amount, order.currency) : '';
	values.pay_link = emailPayLink(order, methods);
	const ships = order.delivery_method === 'ship';
	values.carrier = (ships && order.carrier) || '';
	values.tracking = (ships && order.tracking) || '';
	const missing = ['pay_by', 'valid_until', 'deposit', 'pay_link', 'carrier', 'tracking'].filter(
		(k) => !values[k]
	);
	const lines = template.split('\n');
	return (
		lines
			.filter((l) => lines.length === 1 || !missing.some((k) => l.includes(`{${k}}`)))
			.join('\n')
			.replace(/\{(\w+)\}/g, (all, key: string) => values[key] ?? all)
			// A placeholder left empty leaves no stray words behind it.
			.replace(/ from $/gm, '')
			.replace(/^Hi ,/m, 'Hi,')
			.replace(/[ \t]+$/gm, '')
			.trim()
	);
}
