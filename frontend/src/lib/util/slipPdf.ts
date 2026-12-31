// Packing slips: where an order goes and what's in the box, with no
// prices, to print and put in with it. One page an order.
import type { InvoiceSettings, Order } from '#lib/api/types.ts';
import { dateOnly } from '#lib/util/format.ts';
import { addressLines, orderName } from '#lib/util/orders.ts';
import { invoiceBranded, invoiceClosing, pdfText, pngOf } from '#lib/util/invoicePdf.ts';
import type { jsPDF } from 'jspdf';

export type Slip = {
	/** `Order #12 · Dec 20, 2026`. */
	dated: string;
	/** Where it was sold and its number there, or ''. */
	source: string;
	heading: 'Ship to' | 'For pickup' | 'Deliver to';
	/** Who it's for, and where, a line each. */
	to: string[];
	items: { description: string; detail: string | null; quantity: number }[];
	pieces: number;
	/** The order's note for its customer, else the usual one. */
	note: string;
};

/** What a slip says: the same on the page and in the PDF. */
export function slipOf(order: Order, brand: InvoiceSettings): Slip {
	const who = order.customer_details;
	const to: string[] = [];
	if (who?.company) to.push(who.company);
	if (who?.name && who.name !== who.company) to.push(who.name);
	if (who?.address && order.delivery_method !== 'pickup')
		to.push(...addressLines(who.address, who.name).filter((l) => !to.includes(l)));
	return {
		dated: [`Order ${orderName(order)}`, dateOnly(order.ordered_on)].filter(Boolean).join(' · '),
		source: [order.source ?? '', order.external_ref ? `#${order.external_ref}` : '']
			.filter(Boolean)
			.join(' '),
		heading:
			order.delivery_method === 'pickup'
				? 'For pickup'
				: order.delivery_method === 'delivery'
					? 'Deliver to'
					: 'Ship to',
		to,
		items: order.items.map((i) => ({
			description: i.description,
			detail: [i.sku, i.filament_name].filter(Boolean).join(' · ') || null,
			quantity: i.quantity
		})),
		pieces: order.items.reduce((n, i) => n + i.quantity, 0),
		note: invoiceClosing(order, brand)
	};
}

export function slipFileName(orders: Pick<Order, 'number'>[]): string {
	return orders.length === 1 ? `packing-slip-${orders[0].number}.pdf` : 'packing-slips.pdf';
}

/** The slips as one PDF, a page an order. */
export async function slipsPdf({
	orders,
	brand
}: {
	orders: Order[];
	brand: InvoiceSettings;
}): Promise<jsPDF> {
	const { jsPDF } = await import('jspdf');
	const letter = ['USD', 'CAD', 'MXN'].includes(orders[0]?.currency ?? '');
	const doc = new jsPDF({ unit: 'pt', format: letter ? 'letter' : 'a4' });
	const W = doc.internal.pageSize.getWidth();
	const H = doc.internal.pageSize.getHeight();
	const M = 48;
	const right = W - M;
	const logo = brand.logo ? await pngOf(brand.logo) : null;
	const ink = (v: number) => doc.setTextColor(v, v, v);
	const font = (size: number, style: 'normal' | 'bold' | 'italic' = 'normal') => {
		doc.setFont('helvetica', style);
		doc.setFontSize(size);
	};
	const write = (text: string, x: number, at: number, width: number, gap: number) => {
		const lines = doc.splitTextToSize(pdfText(text), width) as string[];
		lines.forEach((l, n) => doc.text(l, x, at + n * gap));
		return lines.length * gap;
	};

	orders.forEach((order, n) => {
		if (n) doc.addPage();
		const s = slipOf(order, brand);
		let y = M;
		let left = 0;
		if (invoiceBranded(brand)) {
			if (logo) {
				const scale = Math.min(170 / logo.w, 60 / logo.h, 1);
				doc.addImage(logo.data, 'PNG', M, y, logo.w * scale, logo.h * scale);
				left += logo.h * scale + 8;
			}
			if (brand.business_name) {
				font(14, 'bold');
				ink(15);
				left += write(brand.business_name, M, y + left + 11, 260, 17);
			}
		}
		font(20, 'bold');
		ink(15);
		doc.text('Packing slip', right, y + 16, { align: 'right' });
		font(10);
		ink(71);
		doc.text(pdfText(s.dated), right, y + 32, { align: 'right' });
		if (s.source) doc.text(pdfText(s.source), right, y + 45, { align: 'right' });
		y += Math.max(left, 50) + 20;

		if (s.to.length) {
			font(8, 'bold');
			ink(100);
			doc.text(s.heading.toUpperCase(), M, y);
			y += 15;
			for (const [k, l] of s.to.entries()) {
				font(12, k === 0 ? 'bold' : 'normal');
				ink(15);
				y += write(l, M, y, 300, 15);
			}
			y += 16;
		}

		// The items: what and how many.
		font(10, 'bold');
		ink(15);
		doc.text('Item', M, y);
		doc.text('Qty', right, y, { align: 'right' });
		doc.setDrawColor(203, 203, 203);
		doc.line(M, y + 6, right, y + 6);
		y += 22;
		for (const i of s.items) {
			if (y > H - M - 40) {
				doc.addPage();
				y = M;
			}
			font(10);
			ink(15);
			const h = write(i.description, M, y, right - M - 60, 13);
			doc.text(String(i.quantity), right, y, { align: 'right' });
			y += h;
			if (i.detail) {
				font(8);
				ink(100);
				y += write(i.detail, M, y, right - M - 60, 11);
			}
			y += 8;
		}
		font(10, 'bold');
		ink(15);
		doc.line(M, y - 4, right, y - 4);
		doc.text(`${s.pieces} ${s.pieces === 1 ? 'piece' : 'pieces'}`, right, y + 10, {
			align: 'right'
		});
		y += 34;

		if (s.note) {
			font(11, 'italic');
			ink(51);
			const lines = doc.splitTextToSize(pdfText(s.note), right - M) as string[];
			lines.forEach((l, k) => doc.text(l, W / 2, y + k * 15, { align: 'center' }));
		}
	});
	return doc;
}
