// An order's invoice or quote as a PDF file, laid out like the invoice page:
// to download, or to attach to an email. jsPDF is loaded only when a PDF is
// made.
import type { InvoiceSettings, Order, PaymentMethod, TaxSettings } from '#lib/api/types.ts';
import { invoiceTax } from '#lib/util/invoiceTax.ts';
import { dateOnly, money } from '#lib/util/format.ts';
import {
	addressLines,
	orderName,
	paymentsOn,
	surchargeOn,
	surchargeText
} from '#lib/util/orders.ts';
import { qrPath } from '#lib/util/label.ts';
import type { jsPDF } from 'jspdf';

export type InvoiceParts = {
	/** Says who it's for, in its customer_details. */
	order: Order;
	brand: InvoiceSettings;
	methods: PaymentMethod[];
	/** The shop's tax settings: its tax ID, and where it's registered. */
	tax?: TaxSettings | null;
};

/** Quote or Invoice. */
export function invoiceKind(order: Pick<Order, 'status'>): 'Quote' | 'Invoice' {
	return order.status === 'quote' ? 'Quote' : 'Invoice';
}

/** What the invoice or quote is called by: an invoice by its own number
 * ("7"), a quote, or an order from before invoice numbers, by the order's
 * ("#12"). */
export function invoiceNumber(
	order: Pick<Order, 'status' | 'number'> & { invoice_number?: number | null }
): string {
	return order.status !== 'quote' && order.invoice_number
		? String(order.invoice_number)
		: orderName(order);
}

/** The file's name, such as "Invoice 7.pdf". */
export function invoiceFileName(
	order: Pick<Order, 'status' | 'number'> & { invoice_number?: number | null }
): string {
	return `${invoiceKind(order)} ${invoiceNumber(order).replace('#', '')}.pdf`;
}

/** What's left to pay, on a quote too: a deposit may be paid on it. */
export function invoiceDue(order: Order): number {
	return order.balance;
}

/** The deposit still to pay, as the invoice or quote asks for it; null when
 * there's none. */
export function invoiceDeposit(
	order: Pick<Order, 'deposit'>
): { label: string; amount: number } | null {
	const d = order.deposit;
	if (!d || d.due <= 0) return null;
	if (d.due < d.amount) return { label: 'Left of the deposit', amount: d.due };
	return {
		label: d.pct != null ? `Deposit to start (${d.pct}%)` : 'Deposit to start',
		amount: d.due
	};
}

/** What the ways to pay are for: on a quote its deposit, while one is still
 * to pay, else what's left. */
export function invoiceAsks(order: Order): number {
	const deposit = order.status === 'quote' ? invoiceDeposit(order) : null;
	return deposit?.amount ?? invoiceDue(order);
}

/** When it's to be paid by, while something is: "Dec 20, 2026", or ''. A
 * quote says no date. */
export function invoicePayBy(
	order: Pick<Order, 'status' | 'balance'> & { payment_due_on?: string | null }
): string {
	const asks = order.status !== 'quote' && order.status !== 'cancelled' && order.balance > 0;
	return asks ? dateOnly(order.payment_due_on ?? null) : '';
}

/** The last day a quote's prices hold: "Dec 20, 2026", or ''. */
export function quoteValidUntil(
	order: Pick<Order, 'status'> & { valid_until?: string | null }
): string {
	return order.status === 'quote' ? dateOnly(order.valid_until ?? null) : '';
}

/** The line under the title: an invoice's order, its day and when to pay
 * by. When the work is due is the shop's own, so it isn't said. */
export function invoiceDated(order: Order): string {
	const by = invoicePayBy(order);
	const until = quoteValidUntil(order);
	return [
		order.status !== 'quote' && order.invoice_number ? `Order ${orderName(order)}` : '',
		dateOnly(order.ordered_on),
		by ? `Pay by ${by}` : '',
		until ? `Valid until ${until}` : ''
	]
		.filter(Boolean)
		.join(' · ');
}

/** Whether the invoice has a business header: a logo, name or details. */
export function invoiceBranded(brand: InvoiceSettings): boolean {
	return !!(brand.logo || brand.business_name || brand.business_details);
}

/** The note at the bottom: the order's own, else the usual one. */
export function invoiceClosing(order: Pick<Order, 'invoice_note'>, brand: InvoiceSettings): string {
	return order.invoice_note || brand.note || '';
}

/** A way to pay, as an invoice lists it. */
export type WayToPay = Pick<
	PaymentMethod,
	'id' | 'name' | 'details' | 'link' | 'surcharge_pct' | 'surcharge_flat' | 'recommended'
>;

/** The ways to pay an invoice lists: the order's own Stripe link while it
 * can be paid, then the shop's methods, recommended first. */
export function waysToPay(
	methods: PaymentMethod[],
	order: Pick<Order, 'stripe_links'>
): WayToPay[] {
	const stripe = (order.stripe_links ?? [])
		.filter((l) => l.state === 'open' && l.url)
		.map((l) => ({
			id: l.id,
			name: 'Pay online',
			// Its own amount: it can be for all of it while a deposit is due.
			details: `${money(l.amount, l.currency)}${l.asks === 'deposit' ? ' deposit' : ''}, through Stripe${l.live ? '' : ' (test)'}`,
			link: l.url,
			surcharge_pct: 0,
			surcharge_flat: 0,
			recommended: false
		}));
	return [
		...stripe,
		...methods
			.filter((m) => m.on_invoices)
			.sort((a, b) => Number(b.recommended) - Number(a.recommended))
	];
}

/** `amount` as a payment page's address takes it: "25.00", or "2500" in a
 * currency without cents. */
function plainAmount(amount: number, currency: string): string {
	let digits = 2;
	try {
		digits =
			new Intl.NumberFormat('en', { style: 'currency', currency }).resolvedOptions()
				.maximumFractionDigits ?? 2;
	} catch {
		// Not a currency it knows: two decimals.
	}
	return amount.toFixed(digits);
}

/** Where to pay `due` this way online, with any surcharge in the amount;
 * null without a link. */
export function payLink(
	m: Pick<PaymentMethod, 'link' | 'surcharge_pct' | 'surcharge_flat'>,
	due: number,
	currency: string
): string | null {
	if (!m.link?.startsWith('https://') || !(due > 0)) return null;
	return m.link
		.replaceAll('{amount}', plainAmount(due + surchargeOn(m, due), currency))
		.replaceAll('{currency}', currency);
}

/** The link an email gives: the first way to pay on the invoice that has
 * one, so the order's own leads, then a recommended one. '' without one. */
export function emailPayLink(order: Order, methods: PaymentMethod[]): string {
	if (order.status === 'cancelled') return '';
	for (const m of waysToPay(methods, order)) {
		const link = payLink(m, invoiceAsks(order), order.currency);
		if (link) return link;
	}
	return '';
}

/** A link as it's read, without the https://. */
export function shownLink(link: string): string {
	return link.replace(/^https:\/\//, '');
}

// The PDF's built-in fonts only have the Windows-1252 characters.
const CP1252_EXTRA = '€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ';
const fits = (c: string) => (c.codePointAt(0) ?? 0) <= 0xff || CP1252_EXTRA.includes(c);
// Letters with a stroke or a dot that don't come apart into a letter and an
// accent, as Central European names have them.
const PLAIN: Record<string, string> = {
	Ł: 'L',
	ł: 'l',
	Đ: 'D',
	đ: 'd',
	Ħ: 'H',
	ħ: 'h',
	ı: 'i',
	Ŀ: 'L',
	ŀ: 'l',
	Ø: 'O',
	ø: 'o'
};
/**
 * Text the built-in fonts can show: a letter they lack loses its accent
 * ("Dvořák" prints "Dvorák"), and anything else becomes a close one or "?".
 */
export function pdfText(s: string): string {
	return s
		.replace(/[\u2212\u2010\u2011]/g, '-')
		.replace(/[\u202f\u2009\u2007]/g, ' ')
		.replace(/[\u2018\u2019]/g, "'")
		.replace(/./gu, (c) => {
			if (fits(c)) return c;
			if (PLAIN[c]) return PLAIN[c];
			const bare = c.normalize('NFD').replace(/\p{M}/gu, '');
			return bare && [...bare].every(fits) ? bare : '?';
		});
}

/**
 * An amount the built-in fonts can show: with the currency's code, such as
 * "INR 1,200.00", where its symbol (₹, ₩, ₪, zł, Kč) isn't in them.
 */
export function pdfMoney(amount: number, currency: string): string {
	const shown = money(amount, currency);
	if ([...shown].every((c) => fits(c) || /[\u202f\u2009\u2007\u2212]/.test(c))) {
		return pdfText(shown);
	}
	try {
		return pdfText(
			new Intl.NumberFormat(undefined, {
				style: 'currency',
				currency,
				currencyDisplay: 'code'
			}).format(amount)
		);
	} catch {
		return `${currency} ${amount.toFixed(2)}`;
	}
}

/** A data: URL picture as PNG with its size, or null where it can't be read. */
export async function pngOf(src: string): Promise<{ data: string; w: number; h: number } | null> {
	if (typeof document === 'undefined' || typeof Image === 'undefined') return null;
	try {
		const img = new Image();
		img.src = src;
		await img.decode();
		const canvas = document.createElement('canvas');
		canvas.width = img.naturalWidth;
		canvas.height = img.naturalHeight;
		const ctx = canvas.getContext('2d');
		if (!ctx || !canvas.width || !canvas.height) return null;
		ctx.drawImage(img, 0, 0);
		return { data: canvas.toDataURL('image/png'), w: canvas.width, h: canvas.height };
	} catch {
		return null;
	}
}

/** The invoice or quote as a PDF. */
export async function invoicePdf({ order, brand, methods, tax }: InvoiceParts): Promise<jsPDF> {
	const taxed = invoiceTax(order, tax ?? null);
	const { jsPDF } = await import('jspdf');
	// Letter paper where it's the custom, A4 elsewhere.
	const letter = ['USD', 'CAD', 'MXN'].includes(order.currency);
	const doc = new jsPDF({ unit: 'pt', format: letter ? 'letter' : 'a4' });
	const W = doc.internal.pageSize.getWidth();
	const H = doc.internal.pageSize.getHeight();
	const M = 48;
	const right = W - M;
	const kind = invoiceKind(order);
	const cur = order.currency;
	const m = (n: number) => pdfMoney(n, cur);
	const branded = invoiceBranded(brand);
	let y = M;

	const ink = (shade: 'dark' | 'mid' | 'light') =>
		doc.setTextColor(
			...({ dark: [15, 23, 42], mid: [71, 85, 105], light: [100, 116, 139] }[shade] as [
				number,
				number,
				number
			])
		);
	const font = (size: number, style: 'normal' | 'bold' | 'italic' = 'normal') => {
		doc.setFont('helvetica', style);
		doc.setFontSize(size);
	};
	const line = (y1: number, x1 = M, x2 = right, shade = 203) => {
		doc.setDrawColor(shade, shade, shade);
		doc.setLineWidth(0.75);
		doc.line(x1, y1, x2, y1);
	};
	/** Room for `h` more points, or a new page. */
	const room = (h: number) => {
		if (y + h > H - M) {
			doc.addPage();
			y = M;
		}
	};
	/** Lines of text at x, wrapped to `width`; returns the height used. */
	const write = (text: string, x: number, at: number, width: number, gap: number) => {
		const lines = doc.splitTextToSize(pdfText(text), width) as string[];
		lines.forEach((l, n) => doc.text(l, x, at + n * gap));
		return lines.length * gap;
	};

	// Who it's for.
	const billTo = (x: number, at: number, width: number): number => {
		const who = order.customer_details;
		if (!who.name) return 0;
		const name = who.name;
		let h = 0;
		if (branded) {
			font(8, 'bold');
			ink('light');
			doc.text(kind === 'Quote' ? 'FOR' : 'BILL TO', x, at);
			h += 13;
		}
		font(10, 'bold');
		ink('dark');
		// A business leads, with who to deal with there under it.
		if (who.company) h += write(who.company, x, at + h, width, 13);
		font(10, who.company ? 'normal' : 'bold');
		if (name !== who.company) h += write(name, x, at + h, width, 13);
		font(10);
		const bills = who.billing ?? who.address;
		const rest = [
			...(bills ? addressLines(bills).filter((l) => l !== name) : []),
			who.email ?? '',
			who.phone ?? ''
		].filter(Boolean);
		for (const l of rest) h += write(l, x, at + h, width, 13);
		return h;
	};
	// Where it goes, when it's billed somewhere else.
	const shipTo = (x: number, at: number, width: number): number => {
		const who = order.customer_details;
		if (!who.name || !who.billing || !who.address) return 0;
		font(8, 'bold');
		ink('light');
		doc.text(order.delivery_method === 'pickup' ? 'ADDRESS' : 'SHIP TO', x, at);
		let h = 13;
		font(10);
		ink('dark');
		for (const l of addressLines(who.address, who.name)) h += write(l, x, at + h, width, 13);
		return h;
	};

	// The top: the business on the left and the title on the right, or the
	// title on the left and who it's for on the right.
	const title = `${taxed.title ?? kind} ${invoiceNumber(order)}`;
	const dated = invoiceDated(order);
	const source = [order.source ?? '', order.external_ref ? `#${order.external_ref}` : '']
		.filter(Boolean)
		.join(' ');
	let left = 0;
	if (branded) {
		if (brand.logo) {
			const png = await pngOf(brand.logo);
			if (png) {
				const scale = Math.min(170 / png.w, 60 / png.h, 1);
				doc.addImage(png.data, 'PNG', M, y, png.w * scale, png.h * scale);
				left += png.h * scale + 8;
			}
		}
		if (brand.business_name) {
			font(14, 'bold');
			ink('dark');
			left += write(brand.business_name, M, y + left + 11, 260, 17);
		}
		if (brand.business_details) {
			font(9);
			ink('mid');
			for (const l of brand.business_details.split('\n'))
				left += write(l, M, y + left + 10, 260, 12);
		}
		font(20, 'bold');
		ink('dark');
		doc.text(pdfText(title), right, y + 16, { align: 'right' });
		font(10);
		ink('mid');
		doc.text(pdfText(dated), right, y + 32, { align: 'right' });
		if (source) doc.text(pdfText(source), right, y + 45, { align: 'right' });
		y += Math.max(left, source ? 50 : 38) + 18;
		const h = Math.max(billTo(M, y + 8, 240), shipTo(M + 270, y + 8, 240));
		if (h) y += h + 12;
	} else {
		font(20, 'bold');
		ink('dark');
		doc.text(pdfText(title), M, y + 16);
		font(10);
		ink('mid');
		doc.text(pdfText(dated), M, y + 32);
		if (source) doc.text(pdfText(source), M, y + 45);
		const x = W / 2 + 40;
		let h = billTo(x, y + 8, right - x);
		const s = shipTo(x, y + 8 + h + 10, right - x);
		if (s) h += s + 10;
		y += Math.max(source ? 50 : 38, h + 8) + 10;
	}

	// The items.
	const cols = { qty: right - 190, price: right - 95, amount: right };
	const head = () => {
		y += 18;
		font(10, 'bold');
		ink('dark');
		doc.text('Item', M, y);
		doc.text('Qty', cols.qty, y, { align: 'right' });
		doc.text('Price', cols.price, y, { align: 'right' });
		doc.text('Amount', cols.amount, y, { align: 'right' });
		y += 7;
		line(y, M, right, 203);
		y += 15;
	};
	head();
	for (const i of order.items) {
		font(10);
		const desc = doc.splitTextToSize(pdfText(i.description), cols.qty - 50 - M) as string[];
		// Under it, smaller: its filament, and whether the tax leaves it out.
		const under = [i.filament_name, taxed.untaxedItems.has(i.id) ? 'No tax' : null]
			.filter(Boolean)
			.join(' · ');
		const extra = under ? 12 : 0;
		const h = desc.length * 13 + extra;
		if (y + h > H - M) {
			doc.addPage();
			y = M - 18;
			head();
		}
		ink('dark');
		desc.forEach((l, n) => doc.text(l, M, y + n * 13));
		doc.text(String(i.quantity), cols.qty, y, { align: 'right' });
		doc.text(m(i.unit_price), cols.price, y, { align: 'right' });
		doc.text(m(i.unit_price * i.quantity), cols.amount, y, { align: 'right' });
		if (under) {
			font(8);
			ink('light');
			doc.text(pdfText(under), M, y + desc.length * 13 - 1);
		}
		y += h;
		line(y - 7, M, right, 235);
		y += 6;
	}

	// The totals, on the right.
	const tx = right - 200;
	const row = (label: string, value: string, style: 'normal' | 'bold' = 'normal', size = 10) => {
		room(16);
		font(size, style);
		ink('dark');
		doc.text(pdfText(label), tx, y);
		doc.text(value, right, y, { align: 'right' });
		y += size + 5;
	};
	const rule = () => {
		line(y - 9, tx, right, 203);
		y += 4;
	};
	y += 6;
	row('Subtotal', m(order.subtotal));
	if (order.discount) row('Discount', `-${m(order.discount)}`);
	if (order.shipping) row('Shipping', m(order.shipping));
	for (const l of taxed.added) row(l.label, m(l.amount));
	// Tax inside the prices, under the total and never added to it again.
	const inside = () => {
		for (const l of taxed.included) row(l.label, m(l.amount), 'normal', 9);
	};
	const counted = paymentsOn(order);
	const credits = order.credits ?? [];
	if (counted.length || credits.length) {
		rule();
		row('Total', m(order.total), 'bold');
		inside();
		// What was taken back, so the balance adds up.
		for (const c of credits)
			row(`Credit note CN-${c.number} ${dateOnly(c.credited_on)}`, `-${m(c.money)}`);
		for (const p of counted)
			row(
				`${p.kind === 'refund' ? 'Refunded' : 'Paid'} ${dateOnly(p.paid_on)}${p.method ? ` · ${p.method}` : ''}`,
				p.kind === 'refund' ? m(p.amount) : `-${m(p.amount)}`
			);
		rule();
		row(order.balance < 0 ? 'Overpaid' : 'Balance due', m(Math.abs(order.balance)), 'bold', 12);
	} else {
		rule();
		row('Total', m(order.total), 'bold', 12);
		inside();
	}
	const deposit = invoiceDeposit(order);
	if (deposit) row(deposit.label, m(deposit.amount), 'bold');

	// What the tax is, and who it's due to.
	const said = [...taxed.notes, ...(taxed.sellerId ? [taxed.sellerId] : [])];
	if (said.length) {
		y += 8;
		font(9);
		ink('mid');
		for (const l of said) {
			room(14);
			y += write(l, M, y, right - M, 12);
		}
	}

	// How to pay.
	const due = invoiceAsks(order);
	const ways = waysToPay(methods, order);
	if (ways.length && due > 0) {
		y += 16;
		room(30);
		font(11, 'bold');
		ink('dark');
		doc.text('Ways to pay', M, y);
		y += 16;
		for (const w of ways) {
			const extra = surchargeOn(w, due);
			const link = payLink(w, due, cur);
			// Its QR code goes on the right, big enough for a phone to read.
			const QR = 72;
			room(link ? QR : extra > 0 ? 28 : 16);
			const top = y - 9;
			const edge = link ? right - QR - 16 : right;
			if (link) {
				const qr = qrPath(link, 0);
				const unit = QR / qr.size;
				doc.setFillColor(0, 0, 0);
				for (const [, qx, qy, run] of qr.d.matchAll(/M(\d+) (\d+)h(\d+)/g))
					doc.rect(
						right - QR + Number(qx) * unit,
						top + Number(qy) * unit,
						Number(run) * unit,
						unit,
						'F'
					);
				doc.link(right - QR, top, QR, QR, { url: link });
			}
			font(10, 'bold');
			ink('dark');
			const name = pdfText(w.name + (w.recommended ? ' (recommended)' : ''));
			doc.text(name, M, y);
			if (w.details) {
				const nx = M + doc.getTextWidth(name);
				font(10);
				ink('mid');
				y += write(` · ${w.details}`, nx, y, edge - nx, 13) - 13;
			}
			y += 13;
			if (extra > 0) {
				font(8);
				ink('light');
				doc.text(
					pdfText(
						`${surchargeText(w, cur)}: adds ${money(extra, cur)}, for ${money(due + extra, cur)} in all`
					),
					M,
					y
				);
				y += 12;
			}
			if (link) {
				font(9);
				doc.setTextColor(29, 78, 216);
				const h = write(shownLink(link), M, y, edge - M, 12);
				doc.link(M, y - 9, edge - M, h, { url: link });
				y = Math.max(y + h, top + QR + 24);
			}
			y += 3;
		}
	}

	if (order.tracking && order.delivery_method === 'ship') {
		y += 12;
		room(16);
		font(10);
		ink('dark');
		y += write(
			`Shipped${order.carrier ? ` with ${order.carrier}` : ''}, tracking number ${order.tracking}.`,
			M,
			y,
			right - M,
			13
		);
	}

	const closing = invoiceClosing(order, brand);
	if (closing) {
		y += 26;
		font(11, 'italic');
		ink('mid');
		for (const l of closing.split('\n')) {
			const lines = doc.splitTextToSize(pdfText(l), right - M) as string[];
			for (const t of lines) {
				room(15);
				doc.text(t, W / 2, y, { align: 'center' });
				y += 15;
			}
		}
	}

	// Page numbers when it runs over.
	const pages = doc.getNumberOfPages();
	if (pages > 1) {
		for (let p = 1; p <= pages; p++) {
			doc.setPage(p);
			font(8);
			ink('light');
			doc.text(`${pdfText(title)} · page ${p} of ${pages}`, W / 2, H - 24, { align: 'center' });
		}
	}
	doc.setProperties({ title: pdfText(title), creator: 'Rollcall' });
	return doc;
}

/** The PDF in base64, to send. */
export function pdfBase64(doc: jsPDF): string {
	return doc.output('datauristring').split(',')[1] ?? '';
}
