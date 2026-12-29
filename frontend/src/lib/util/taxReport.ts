// The tax report's periods, words and CSV. The sums are the server's.
import type { TaxCheckWhy, TaxReport } from '#lib/api/types.ts';
import { UNTAXED_REASONS } from '#lib/util/orders.ts';

export type PeriodKind = 'month' | 'quarter' | 'year';

const iso = (y: number, m: number, d: number) =>
	`${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
const lastDay = (y: number, m: number) => new Date(Date.UTC(y, m, 0)).getUTCDate();

/** The month, quarter or year a day falls in. */
export function period(kind: PeriodKind, day: string): { from: string; to: string } {
	const [y, m] = day.split('-').map(Number);
	const first = kind === 'month' ? m : kind === 'quarter' ? m - ((m - 1) % 3) : 1;
	const last = kind === 'month' ? m : kind === 'quarter' ? first + 2 : 12;
	return { from: iso(y, first, 1), to: iso(y, last, lastDay(y, last)) };
}

/** The first day of the period `by` periods on from the one starting `from`. */
export function shift(kind: PeriodKind, from: string, by: number): string {
	const [y, m] = from.split('-').map(Number);
	const months = (kind === 'month' ? 1 : kind === 'quarter' ? 3 : 12) * by;
	const n = y * 12 + (m - 1) + months;
	return iso(Math.floor(n / 12), (n % 12) + 1, 1);
}

export function untaxedLabel(reason: string): string {
	if (reason === 'not_said') return 'No tax, no reason given';
	return UNTAXED_REASONS.find((r) => r.value === reason)?.label ?? reason;
}

const CHECKS: Record<TaxCheckWhy, string> = {
	typed_tax: 'Tax typed by hand, not worked out',
	collected_by_unknown: "Can't tell who collected the tax",
	untaxed_no_reason: 'No tax, and no reason given',
	no_address: 'Shipped with tax, but no address',
	cancelled_with_money: 'Cancelled with money still on it'
};
export function checkLabel(why: TaxCheckWhy): string {
	return CHECKS[why] ?? why;
}

/** One CSV cell: quoted where it must be, and kept from being read as a
 * formula when it's text starting with =, +, - or @. */
export function csvCell(v: string | number | null | undefined): string {
	if (v == null) return '';
	if (typeof v === 'number') return String(v);
	const s = /^[=+\-@]/.test(v) ? `'${v}` : v;
	return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

/** Every sale and credit note in the report, one row each. */
export function taxReportCsv(report: TaxReport): string {
	const head = [
		'Kind',
		'Date',
		'Currency',
		'Order',
		'Invoice',
		'Credit note',
		'Country',
		'Region',
		'Tax',
		'Rate %',
		'Tax mode',
		'Collected by',
		'Source',
		'Sales',
		'Shipping',
		'Tax'
	];
	const rows = [head.join(',')];
	for (const c of report.currencies)
		for (const l of c.lines)
			rows.push(
				[
					l.kind === 'credit' ? 'Credit note' : 'Sale',
					l.date,
					c.currency,
					l.number,
					l.invoice_number,
					l.credit_number,
					l.country,
					l.region,
					l.tax_name,
					l.rate,
					l.tax_mode,
					l.collected_by,
					l.source,
					l.sales,
					l.shipping,
					l.tax
				]
					.map(csvCell)
					.join(',')
			);
	return rows.join('\r\n') + '\r\n';
}
