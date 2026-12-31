// The tax report's periods, words and CSV.
import { describe, expect, it } from 'vitest';
import type { TaxReport } from '#lib/api/types.ts';
import { csvCell, period, shift, taxReportCsv, untaxedLabel, checkLabel } from './taxReport.ts';

describe('a report period', () => {
	it('is a month, a quarter or a year around a day', () => {
		expect(period('month', '2026-02-14')).toEqual({ from: '2026-02-01', to: '2026-02-28' });
		expect(period('month', '2028-02-14')).toEqual({ from: '2028-02-01', to: '2028-02-29' });
		expect(period('quarter', '2026-11-30')).toEqual({ from: '2026-10-01', to: '2026-12-31' });
		expect(period('year', '2026-06-01')).toEqual({ from: '2026-01-01', to: '2026-12-31' });
	});

	it('steps back and on by its own length', () => {
		expect(shift('month', '2026-01-01', -1)).toBe('2025-12-01');
		expect(shift('quarter', '2026-01-01', 1)).toBe('2026-04-01');
		expect(shift('year', '2026-01-01', -1)).toBe('2025-01-01');
	});
});

describe('the report says', () => {
	it('why a sale had no tax, and why one needs a look', () => {
		expect(untaxedLabel('resale')).toBe('Bought to resell');
		expect(untaxedLabel('not_said')).toBe('No tax, no reason given');
		expect(checkLabel('typed_tax')).toBe('Tax typed by hand, not worked out');
		expect(checkLabel('cancelled_with_money')).toBe('Cancelled with money still on it');
	});
});

describe('the CSV', () => {
	it('keeps a spreadsheet from running a cell as a formula', () => {
		expect(csvCell('=SUM(A1)')).toBe("'=SUM(A1)");
		expect(csvCell('+1')).toBe("'+1");
		expect(csvCell('@me')).toBe("'@me");
		expect(csvCell('-x')).toBe("'-x");
		expect(csvCell('a, "b"')).toBe('"a, ""b"""');
		// Numbers are numbers, negative ones too.
		expect(csvCell(-1.37)).toBe('-1.37');
		expect(csvCell(null)).toBe('');
	});

	it('has a row for each sale and credit note', () => {
		const report = {
			from: '2026-11-01',
			to: '2026-11-30',
			currencies: [
				{
					currency: 'USD',
					lines: [
						{
							kind: 'sale',
							order_id: 'o1',
							number: 12,
							invoice_number: 7,
							credit_number: null,
							date: '2026-11-10',
							country: 'US',
							region: 'TX',
							tax_name: 'Sales tax',
							rate: 8.25,
							tax_mode: 'rate',
							collected_by: 'seller',
							source: '=cmd',
							sales: 64.45,
							shipping: 8.5,
							tax: 5.32
						},
						{
							kind: 'credit',
							order_id: 'o1',
							number: 12,
							invoice_number: 7,
							credit_number: 'CN-1',
							date: '2026-11-20',
							country: 'US',
							region: 'TX',
							tax_name: 'Sales tax',
							rate: 8.25,
							tax_mode: 'rate',
							collected_by: 'seller',
							source: null,
							sales: -16.53,
							shipping: 0,
							tax: -1.37
						}
					]
				}
			]
		} as unknown as TaxReport;
		const rows = taxReportCsv(report).trimEnd().split('\r\n');
		expect(rows[0]).toBe(
			'Kind,Date,Currency,Order,Invoice,Credit note,Country,Region,Tax,Rate %,Tax mode,Collected by,Source,Sales,Shipping,Tax'
		);
		expect(rows[1]).toBe(
			"Sale,2026-11-10,USD,12,7,,US,TX,Sales tax,8.25,rate,seller,'=cmd,64.45,8.5,5.32"
		);
		expect(rows[2]).toBe(
			'Credit note,2026-11-20,USD,12,7,CN-1,US,TX,Sales tax,8.25,rate,seller,,-16.53,0,-1.37'
		);
	});
});
