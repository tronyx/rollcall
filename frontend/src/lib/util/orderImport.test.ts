import { describe, expect, it } from 'vitest';
import {
	amount,
	date,
	dayComesFirst,
	guessOrderColumns,
	guessSource,
	orderTotal,
	toOrders
} from './orderImport.ts';
import { readFile } from './tableFile.ts';

function read(lines: string[], dayFirst = false) {
	const f = readFile('orders.csv', lines.join('\n'));
	const map = guessOrderColumns(f.headers, f.rows);
	return { map, ...toOrders(f.rows, map, { dayFirst, otherwise: 'confirmed' }) };
}

describe('orders from a file', () => {
	it("reads another shop's export: a row for each item, the order on its first", () => {
		const head =
			'Name,Email,Financial Status,Paid at,Fulfillment Status,Fulfilled at,Currency,Subtotal,Shipping,Taxes,Total,Discount Code,Discount Amount,Shipping Method,Created at,Lineitem quantity,Lineitem name,Lineitem price,Lineitem compare at price,Lineitem sku,Lineitem fulfillment status,Billing Name,Billing Address1,Shipping Name,Shipping Street,Shipping Address1,Shipping Address2,Shipping Company,Shipping City,Shipping Zip,Shipping Province,Shipping Country,Shipping Phone,Notes,Cancelled at,Receipt Number';
		expect(guessSource(head.split(','))).toBe('Shopify');
		const { orders, problems, unknown, mismatched, ...rest } = read([
			head,
			'#1002,jo@example.com,refunded,2026-11-20 09:00:00 -0500,unfulfilled,,USD,5.00,0.00,0.00,5.00,,0.00,,2026-11-20 09:00:00 -0500,1,Egg,5.00,,,pending,Jo Park,,,,,,,,,,,,,2026-11-21 10:00:00 -0500,',
			"#1001,dana@example.com,paid,2026-10-02 10:00:05 -0500,fulfilled,2026-10-04 08:00:00 -0500,USD,23.00,5.00,1.50,27.50,SAVE,2.00,Ground,2026-10-02 10:00:00 -0500,2,Dragon,10.00,,DRG,fulfilled,Dana Reed,9 Oak St,Lee Reed,1 Elm St Apt 5,1 Elm St,Apt 5,,Austin,'78704,TX,US,555-0100,Blue please,,",
			'#1001,dana@example.com,,,,,,,,,,,,,2026-10-02 10:00:00 -0500,1,Egg,3.00,,,fulfilled,,,,,,,,,,,,,,,'
		]);
		expect({ problems, unknown, mismatched }).toEqual({
			problems: [],
			unknown: [],
			mismatched: []
		});
		expect(rest).toMatchObject({ itemless: 0, unnumbered: 0, partly: 0 });
		expect(orders).toHaveLength(2);
		expect(orders[0]).toMatchObject({ number: '#1002', status: 'cancelled', paid: false });
		expect(orders[1]).toMatchObject({
			number: '#1001',
			status: 'shipped',
			ordered_on: '2026-10-02',
			paid: true,
			paid_on: '2026-10-02',
			currency: 'USD',
			discount: 2,
			shipping: 5,
			tax: 1.5,
			notes: 'Blue please',
			items: [
				{ description: 'Dragon', quantity: 2, unit_price: 10, sku: 'DRG' },
				{ description: 'Egg', quantity: 1, unit_price: 3 }
			]
		});
		// It ships to someone other than who bought it.
		expect(orders[1].customer).toMatchObject({
			name: 'Dana Reed',
			email: 'dana@example.com',
			phone: '555-0100',
			addresses: [
				{
					line1: '1 Elm St',
					line2: 'Apt 5',
					city: 'Austin',
					region: 'TX',
					postal_code: '78704',
					recipient: 'Lee Reed'
				}
			]
		});
		expect(orderTotal(orders[1])).toBe(27.5);
	});

	it('reads a plain spreadsheet with one row for each order', () => {
		const { map, orders, unnumbered } = read([
			'Date,Customer,Item,Qty,Total,Paid',
			'10/2/2026,Dana,Vase,2,$24.00,yes',
			'10/14/2026,Lee,Lamp,1,"$1,030.00",no'
		]);
		expect(map).toMatchObject({ ordered_on: 'Date', name: 'Customer', quantity: 'Qty' });
		// The price of one comes from the total when that's all there is.
		expect(orders).toMatchObject([
			{ ordered_on: '2026-10-02', paid: true, items: [{ quantity: 2, unit_price: 12 }] },
			{ ordered_on: '2026-10-14', paid: false, items: [{ quantity: 1, unit_price: 1030 }] }
		]);
		expect(orders[0].status).toBe('confirmed');
		expect(unnumbered).toBe(2);
	});

	it('says which values it cannot read, and which words it does not know', () => {
		const { problems, unknown, itemless } = read([
			'Order number,Order date,Status,Item,Quantity,Price',
			'1,2026-10-02,On its way,Vase,1,5',
			'2,soon,shipped,Vase,1.5,lots',
			'3,2026-10-02,shipped,,,'
		]);
		expect(problems).toEqual([
			'2: “1.5” isn’t a quantity',
			'2: “lots” isn’t an amount',
			'2: “soon” isn’t a date'
		]);
		expect(unknown).toEqual(['on its way']);
		expect(itemless).toBe(1);
	});

	it("points out an order that comes to something else than its file's total", () => {
		const { mismatched, taxInPrices } = read([
			'Order number,Item,Price,Tax,Order total',
			'1,Vase,12,2,12',
			'2,Vase,12,0,12'
		]);
		expect(mismatched).toEqual([{ number: '1', ours: 14, theirs: 12 }]);
		// The prices already had the tax in them.
		expect(taxInPrices).toBe(true);
	});

	it('takes a partly refunded order as paid and counts it', () => {
		const { orders, partly } = read([
			'Order number,Item,Price,Financial Status',
			'1,Vase,12,partially_refunded',
			'2,Vase,12,partially_paid'
		]);
		expect(orders.map((o) => o.paid)).toEqual([true, false]);
		expect(partly).toBe(2);
	});

	it("reads Rollcall's own download, which says how much was paid", () => {
		const { map, orders, partly, unknown, mismatched } = read([
			'order,invoice,ordered_on,status,customer,sold_on,sold_on_number,currency,item,sku,quantity,unit_price,item_total,discount,shipping,tax,tax_in_prices,total,credited,paid,owed',
			'7,3,2026-10-02,completed,Dana,,,USD,Vase,V-1,2,5,10,0,4,1,no,15,0,15,0',
			'8,4,2026-10-03,shipped,Lee,,,USD,Lamp,,1,20,20,0,0,0,no,20,0,5,15'
		]);
		expect(map).toMatchObject({ number: 'order', price: 'unit_price', total: 'total' });
		expect(orders).toMatchObject([
			{ number: '7', status: 'completed', paid: true, customer: { name: 'Dana' } },
			{ number: '8', status: 'shipped', paid: false }
		]);
		expect({ partly, unknown, mismatched }).toEqual({ partly: 1, unknown: [], mismatched: [] });
	});

	it('leaves a guessed column out when it holds nothing of the kind', () => {
		const { map } = read(['Order,Item,Shipping Method,Item Total', '1,Vase,Ground,12']);
		expect(map.shipping).toBeUndefined();
		// An item's total isn't the order's.
		expect(map.total).toBeUndefined();
	});
});

describe('amounts and dates', () => {
	it('reads an amount however it is written', () => {
		const all = ['12', '$1,234.50', '1.234,50 €', '12,50', '1,250', '(5.00)', '-£3', 'USD 7.1'];
		expect(all.map(amount)).toEqual([12, 1234.5, 1234.5, 12.5, 1250, -5, -3, 7.1]);
		expect(['', 'free', '1 for 2', '12 Elm St'].map(amount)).toEqual([null, null, null, null]);
	});

	it('reads a date however it is written', () => {
		expect(date('2026-10-02T23:00:00Z', false)).toBe('2026-10-02');
		expect(date('10/02/26', false)).toBe('2026-10-02');
		expect(date('10/02/2026', true)).toBe('2026-02-10');
		expect(date('10.02.2026', false)).toBe('2026-02-10');
		expect(date('Oct 2, 2026 at 4pm', false)).toBe('2026-10-02');
		expect(date('Fri, 2 October 2026', false)).toBe('2026-10-02');
		expect(['31/31/2026', 'soon', '2026', '2026-02-30'].map((d) => date(d, false))).toEqual([
			'',
			'',
			'',
			''
		]);
	});

	it('tells which way round the dates are, or that it cannot', () => {
		const way = (...days: string[]) =>
			dayComesFirst(
				days.map((d) => ({ d })),
				{ ordered_on: 'd' }
			);
		expect(way('02/10/2026', '13/10/2026')).toBe(true);
		expect(way('02/10/2026', '10/13/2026')).toBe(false);
		expect(way('02/10/2026')).toBeNull();
		expect(way('2026-10-02')).toBeUndefined();
	});
});
