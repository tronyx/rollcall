// The labels bought at Pirate Ship, from the files it exports: which order
// each is for, and its tracking number, carrier and cost.
import type { Order } from '#lib/api/types.ts';
import { amount, date } from './orderImport.ts';
import { nextStep } from './orders.ts';
import { guessColumns, readFile } from './tableFile.ts';
import { readXlsx } from './xlsx.ts';

export type Label = {
	/** Who it goes to, as names to compare. */
	who: string[];
	/** And as a name to show. */
	name: string;
	zip: string;
	tracking: string;
	carrier: string;
	/** In US dollars, which Pirate Ship charges in. */
	cost: number | null;
	/** The day it was made; empty when the file doesn't say. */
	made: string;
	/** The order's number, when the file has it. */
	order: string;
	/** Why it can't be used, if it can't. */
	problem: string | null;
};

type Column =
	| 'name'
	| 'company'
	| 'zip'
	| 'tracking'
	| 'carrier'
	| 'cost'
	| 'shipped'
	| 'made'
	| 'status'
	| 'error'
	| 'order';

// Pirate Ship's own names first.
const NAMES: [Column, string[]][] = [
	['name', ['recipient', 'name', 'recipient name', 'ship to']],
	['company', ['company']],
	['zip', ['zipcode', 'zip', 'zip code', 'postal code']],
	['tracking', ['tracking number', 'tracking']],
	['carrier', ['carrier']],
	['cost', ['cost', 'postage', 'label cost']],
	['shipped', ['ship date']],
	['made', ['label created date', 'created date']],
	['status', ['status']],
	['error', ['error message']],
	['order', ['order id', 'order number']]
];

const same = (v: string | null | undefined) =>
	(v ?? '').toLowerCase().normalize('NFKD').replace(/\p{M}/gu, '').replace(/\s+/g, ' ').trim();

/** A ZIP code's five digits, with the 0 a spreadsheet takes off its start;
 * another country's code as it is. */
function zipOf(v: string | null | undefined): string {
	const z = (v ?? '').trim();
	const m = z.match(/^(\d{3,5})(?:-\d{4})?$/);
	return m ? m[1].padStart(5, '0') : same(z).replaceAll(' ', '');
}

const orderNumber = (v: string | null | undefined) => (v ?? '').trim().replace(/^#/, '');

function problemOf(tracking: string, status: string, error: string): string | null {
	const undone = status.match(/refund|void|cancel/i);
	if (undone) return /refund/i.test(undone[0]) ? 'it was refunded' : 'it was cancelled';
	if (error) return `Pirate Ship says: ${error}`;
	if (!tracking) return 'it has no tracking number';
	// A long number kept as a number has lost its last digits.
	if (/^\d(\.\d+)?e\+?\d+$/i.test(tracking)) return 'its tracking number is cut short in the file';
	return null;
}

/** The labels in one of Pirate Ship's files, Excel or CSV. Throws an error
 * to show when it isn't one. */
export async function readLabels(file: File): Promise<Label[]> {
	let table: { headers: string[]; rows: Record<string, string>[] };
	try {
		if (/\.xlsx$/i.test(file.name)) {
			const [head = [], ...body] = await readXlsx(await file.arrayBuffer());
			const headers = head.map((h) => h.trim());
			table = {
				headers,
				rows: body.map((r) => Object.fromEntries(headers.map((h, i) => [h, (r[i] ?? '').trim()])))
			};
		} else table = readFile(file.name, await file.text());
	} catch {
		throw new Error('Rollcall can’t read it as an Excel or CSV file.');
	}
	const map = guessColumns(table.headers, NAMES);
	if (!map.tracking || !(map.order || (map.zip && (map.name || map.company))))
		throw new Error('It needs a column with tracking numbers, and names and ZIP codes.');
	return table.rows.map((row) => {
		const c = (k: Column) => (map[k] ? (row[map[k]] ?? '').trim() : '');
		const tracking = c('tracking');
		const cost = c('cost') ? amount(c('cost')) : null;
		const names = [c('name'), c('company')].filter(Boolean);
		return {
			who: names.map(same),
			name: (names[0] ?? '').replace(/\s+/g, ' '),
			zip: zipOf(c('zip')),
			tracking,
			carrier: c('carrier'),
			cost: cost === null || cost < 0 ? null : Math.round(cost * 100) / 100,
			made: date(c('shipped'), false) || date(c('made'), false),
			order: orderNumber(c('order')),
			problem: problemOf(tracking, c('status'), c('error'))
		};
	});
}

export type Found = { order: Order; label: Label };
export type Matched = {
	found: Found[];
	/** The ones to pick an order for, with why and the orders that fit. */
	ask: { label: Label; why: string; fits: Order[] }[];
	/** Already on an order that's shipped. */
	done: Found[];
	bad: Label[];
	/** Every order ready to ship. */
	open: Order[];
};

function goesTo(l: Label, o: Order): { name: boolean; zip: boolean } {
	const d = o.customer_details;
	const names = [d?.address?.recipient, d?.name, d?.company, o.customer_name].map(same);
	return {
		name: l.who.some((w) => names.includes(w)),
		zip: !!l.zip && l.zip === zipOf(d?.address?.postal_code)
	};
}

/**
 * Which order each label is for: by the order's number when the name or ZIP
 * code agrees, else by both name and ZIP code. Anything short of certain is
 * asked about. `orders` are the ones ready to ship and the shipped ones.
 */
export function matchLabels(labels: Label[], orders: Order[]): Matched {
	const open = orders.filter((o) => nextStep(o)?.status === 'shipped');
	const sent = orders.filter((o) => o.tracking && !open.includes(o));
	const m: Matched = { found: [], ask: [], done: [], bad: [], open };
	const byName: Found[] = [];
	const seen = new Set<string>();
	for (const label of labels) {
		if (label.problem) {
			m.bad.push(label);
			continue;
		}
		if (seen.has(label.tracking)) continue;
		seen.add(label.tracking);
		// Typed with spaces in it, it's the same number.
		const gone = sent.find((o) =>
			o
				.tracking!.split(/[,;]/)
				.some((t) => t.replace(/\s/g, '') === label.tracking.replace(/\s/g, ''))
		);
		if (gone) {
			m.done.push({ order: gone, label });
			continue;
		}
		const numbered = label.order
			? orders.filter((o) => {
					const to = goesTo(label, o);
					return (
						(to.name || to.zip) &&
						(String(o.number) === label.order || orderNumber(o.external_ref) === label.order)
					);
				})
			: [];
		if (numbered.length === 1 && open.includes(numbered[0])) {
			m.found.push({ order: numbered[0], label });
			continue;
		}
		const fits = open.filter((o) => {
			const to = goesTo(label, o);
			return to.name && to.zip;
		});
		if (numbered.length) {
			const why =
				numbered.length > 1
					? 'More than one order has its number.'
					: `Its order, #${numbered[0].number}, isn’t waiting to ship.`;
			m.ask.push({ label, why, fits });
		} else if (fits.length === 1) {
			if (label.made && label.made < fits[0].ordered_on)
				m.ask.push({
					label,
					why: `It was made before order #${fits[0].number} was placed.`,
					fits
				});
			else byName.push({ order: fits[0], label });
		} else {
			const why = fits.length
				? `${fits.length} orders fit: ${fits.map((o) => `#${o.number}`).join(', ')}.`
				: 'No order ready to ship has that name and ZIP code.';
			m.ask.push({ label, why, fits });
		}
	}
	for (const f of byName) {
		const rivals = [...m.found, ...byName].filter((x) => x.order.id === f.order.id);
		if (rivals.length > 1)
			m.ask.push({
				label: f.label,
				why: `More than one label fits order #${f.order.number}.`,
				fits: [f.order]
			});
	}
	const asked = new Set(m.ask.map((a) => a.label));
	m.found.push(...byName.filter((f) => !asked.has(f.label)));
	return m;
}

/** What a label puts on its order. */
export type Shipment = { carrier: string; tracking: string; postage: number | null };

/** The orders to ship with what their labels fill in: an order sent in
 * several boxes gets all their numbers, and what they cost together. */
export function toShip(found: Found[]) {
	const orders: Order[] = [];
	const labels: Record<string, Shipment> = {};
	for (const { order, label } of found) {
		// Pirate Ship charges dollars; in another currency it would be wrong.
		const cost = order.currency === 'USD' ? label.cost : null;
		const has = labels[order.id];
		if (!has) {
			orders.push(order);
			labels[order.id] = { carrier: label.carrier, tracking: label.tracking, postage: cost };
			continue;
		}
		has.tracking += `, ${label.tracking}`;
		has.postage =
			has.postage === null || cost === null ? null : Math.round((has.postage + cost) * 100) / 100;
	}
	return { orders, labels };
}
