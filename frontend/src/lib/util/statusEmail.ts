// Telling customers their order has shipped, or is ready for pickup, as it's
// marked so.
import { api, ApiError } from '#lib/api/client.ts';
import type {
	Customer,
	EmailInvoice,
	EmailKind,
	InvoiceEmailSettings,
	InvoiceSettings,
	Order,
	PaymentMethod
} from '#lib/api/types.ts';
import { emailTemplate, fillTemplate } from '#lib/util/invoiceEmail.ts';
import { orderName } from '#lib/util/orders.ts';

/** The emails that go out as an order's status changes. */
export type StatusEmail = Extract<EmailKind, 'shipped' | 'pickup'>;

/** Why an order's customer can't be told, or null when they can. */
export function cantTell(o: Pick<Order, 'source'>, c: Customer | null): string | null {
	if (o.source?.trim().toLowerCase() === 'etsy') return 'Etsy tells its buyers itself';
	if (!c) return 'no customer';
	if (!c.email?.trim()) return 'no email address';
	return null;
}

/** The email for one order, filled in. */
export function statusEmail(
	kind: StatusEmail,
	o: Order,
	c: Customer,
	settings: InvoiceEmailSettings,
	brand: InvoiceSettings,
	methods: PaymentMethod[] = []
): EmailInvoice {
	const t = emailTemplate(kind, settings);
	return {
		to: c.email?.trim() ?? '',
		subject: fillTemplate(t.subject, o, c, brand, methods),
		text: fillTemplate(t.message, o, c, brand, methods),
		kind
	};
}

/** An email ready to go once its order has moved on. */
export interface Ready {
	order: Pick<Order, 'id' | 'number'>;
	email: EmailInvoice;
}

/**
 * Sends them one after another. The orders have moved on already, so one
 * that doesn't go stops nothing: `problem` says which, and why.
 */
export async function sendAll(
	ready: Ready[]
): Promise<{ orders: Order[]; problem: string | null }> {
	const orders: Order[] = [];
	const missed: string[] = [];
	let why = '';
	for (const r of ready) {
		try {
			orders.push(await api.emailInvoice(r.order.id, r.email));
		} catch (e) {
			missed.push(orderName(r.order));
			why ||= e instanceof ApiError ? e.message : 'The email could not be sent.';
		}
	}
	const problem = missed.length
		? `The status is changed, but the email for ${missed.join(', ')} didn’t go: ${why} You can send it from the order’s … menu.`
		: null;
	return { orders, problem };
}
