// A credit note as a PDF, laid out like its page and like the invoice it
// names: to download and keep, or to send the customer.
import type { Credit, InvoiceSettings, Order } from '#lib/api/types.ts';
import { creditNote } from '#lib/util/creditNote.ts';
import { invoiceBranded, pdfMoney, pdfText, pngOf } from '#lib/util/invoicePdf.ts';
import { dateOnly } from '#lib/util/format.ts';
import { addressLines } from '#lib/util/orders.ts';
import type { jsPDF } from 'jspdf';

export type CreditNotePdfParts = { order: Order; credit: Credit; brand: InvoiceSettings };

export async function creditNotePdf({ order, credit, brand }: CreditNotePdfParts): Promise<jsPDF> {
	const note = creditNote(order, credit);
	const { jsPDF } = await import('jspdf');
	const letter = ['USD', 'CAD', 'MXN'].includes(order.currency);
	const doc = new jsPDF({ unit: 'pt', format: letter ? 'letter' : 'a4' });
	const W = doc.internal.pageSize.getWidth();
	const H = doc.internal.pageSize.getHeight();
	const M = 48;
	const right = W - M;
	const m = (n: number) => pdfMoney(n, order.currency);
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
	const line = (at: number, x1 = M, x2 = right, shade = 203) => {
		doc.setDrawColor(shade, shade, shade);
		doc.setLineWidth(0.75);
		doc.line(x1, at, x2, at);
	};
	const room = (h: number) => {
		if (y + h > H - M) {
			doc.addPage();
			y = M;
		}
	};
	const write = (text: string, x: number, at: number, width: number, gap: number) => {
		const lines = doc.splitTextToSize(pdfText(text), width) as string[];
		lines.forEach((l, n) => doc.text(l, x, at + n * gap));
		return lines.length * gap;
	};

	// The business, then the title, then who it's for.
	if (invoiceBranded(brand)) {
		let left = 0;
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
		doc.text(pdfText(note.title), right, y + 16, { align: 'right' });
		font(10);
		ink('mid');
		doc.text(pdfText(note.against), right, y + 32, { align: 'right' });
		doc.text(pdfText(dateOnly(credit.credited_on)), right, y + 45, { align: 'right' });
		y += Math.max(left, 50) + 18;
	} else {
		font(20, 'bold');
		ink('dark');
		doc.text(pdfText(note.title), M, y + 16);
		font(10);
		ink('mid');
		doc.text(pdfText(`${note.against} · ${dateOnly(credit.credited_on)}`), M, y + 32);
		y += 50;
	}
	const who = order.customer_details;
	if (who.name) {
		font(8, 'bold');
		ink('light');
		doc.text('FOR', M, y);
		y += 13;
		font(10, 'bold');
		ink('dark');
		if (who.company) y += write(who.company, M, y, 260, 13);
		font(10, who.company ? 'normal' : 'bold');
		if (who.name !== who.company) y += write(who.name, M, y, 260, 13);
		font(10);
		const bills = who.billing ?? who.address;
		for (const l of [
			...(bills ? addressLines(bills).filter((l) => l !== who.name) : []),
			who.email ?? ''
		].filter(Boolean))
			y += write(l, M, y, 260, 13);
		y += 8;
	}

	// What came back.
	const qty = right - 110;
	y += 18;
	font(10, 'bold');
	ink('dark');
	doc.text('Taken back', M, y);
	doc.text('Qty', qty, y, { align: 'right' });
	doc.text('Amount', right, y, { align: 'right' });
	y += 7;
	line(y);
	y += 15;
	for (const l of note.lines) {
		font(10);
		const desc = doc.splitTextToSize(pdfText(l.label), qty - 50 - M) as string[];
		room(desc.length * 13 + 6);
		ink('dark');
		desc.forEach((d, n) => doc.text(d, M, y + n * 13));
		if (l.quantity != null) doc.text(String(l.quantity), qty, y, { align: 'right' });
		doc.text(m(l.amount), right, y, { align: 'right' });
		y += desc.length * 13;
		line(y - 7, M, right, 235);
		y += 6;
	}

	// The totals.
	const tx = right - 200;
	const row = (label: string, value: string, style: 'normal' | 'bold' = 'normal', size = 10) => {
		room(16);
		font(size, style);
		ink('dark');
		doc.text(pdfText(label), tx, y);
		doc.text(value, right, y, { align: 'right' });
		y += size + 5;
	};
	y += 6;
	if (note.lines.length) row('Subtotal', m(note.subtotal));
	for (const l of note.added) row(l.label, m(l.amount));
	line(y - 9, tx, right);
	y += 4;
	row('Total credited', m(note.total), 'bold', 12);
	for (const l of note.included) row(l.label, m(l.amount), 'normal', 9);
	if (note.refund)
		row(
			`Refunded ${dateOnly(note.refund.paid_on)}${note.refund.method ? ` · ${note.refund.method}` : ''}`,
			m(note.refund.amount)
		);

	const said = [
		credit.reason ? `Reason: ${credit.reason}` : '',
		credit.note ?? '',
		note.refund ? '' : 'Not refunded: it lowers what is owed on the order.',
		credit.tax_estimated ? "The tax is estimated from the order's tax." : ''
	].filter(Boolean);
	if (said.length) {
		y += 10;
		font(10);
		ink('mid');
		for (const l of said) {
			room(14);
			y += write(l, M, y, right - M, 13);
		}
	}
	doc.setProperties({ title: pdfText(note.title), creator: 'Rollcall' });
	return doc;
}
