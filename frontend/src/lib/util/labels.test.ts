// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { matchLabels, readLabels, toShip, type Label } from './labels.ts';
import { xlsx } from '#lib/testing/xlsx.ts';

const HEAD = [
	'Recipient',
	'Company',
	'Tracking Number',
	'Cost',
	'Status',
	'Error Message',
	'Ship Date',
	'Label Created Date',
	'Tracking Status',
	'Tracking Info',
	'Address Line 1',
	'Zipcode',
	'Carrier',
	'Service',
	'Order ID'
];
const file = (name: string, data: BlobPart) => new File([data], name);

const label = (over: Partial<Label> = {}): Label => ({
	who: ['pat lee'],
	name: 'Pat Lee',
	zip: '02134',
	tracking: '1Z1',
	carrier: 'UPS',
	cost: 6.26,
	made: '2026-12-12',
	order: '',
	problem: null,
	...over
});

const order = (n: number, over: Partial<Order> = {}, zip = '02134', name = 'Pat Lee') =>
	({
		id: `o${n}`,
		number: n,
		status: 'ready',
		delivery_method: 'ship',
		currency: 'USD',
		ordered_on: '2026-12-01',
		external_ref: null,
		tracking: null,
		postage: null,
		customer_name: name,
		customer_details: { name, company: null, address: { recipient: null, postal_code: zip } },
		...over
	}) as unknown as Order;

describe('reading Pirate Ship’s file', () => {
	it('takes the tracking, carrier and cost, and a ZIP code that lost its 0', async () => {
		const row = [
			'Pat  Lee',
			'Lee Co',
			'1Z999',
			6.0199999,
			'Purchased',
			'',
			'12/12/26',
			'12/11/26 9:00 AM EST',
			'Delivered',
			'Departed',
			'1 Elm',
			2134,
			'UPS',
			'UPS Ground Saver',
			''
		];
		const [l] = await readLabels(file('a.xlsx', xlsx([HEAD, row])));
		expect(l).toEqual(
			label({ who: ['pat lee', 'lee co'], name: 'Pat Lee', tracking: '1Z999', cost: 6.02 })
		);
	});

	it('reads a CSV file the same way', async () => {
		const csv =
			'Recipient,Tracking Number,Cost,Zipcode,Carrier,Order ID\nPat Lee,9400,$5.10,02134-1234,USPS,#7';
		const [l] = await readLabels(file('a.csv', csv));
		expect(l).toMatchObject({ zip: '02134', tracking: '9400', cost: 5.1, order: '7', made: '' });
	});

	it('says which labels can’t be used', async () => {
		const row = (tracking: string | number, status: string, error = '') =>
			HEAD.map((h) =>
				h === 'Tracking Number'
					? tracking
					: h === 'Status'
						? status
						: h === 'Error Message'
							? error
							: ''
			);
		const got = await readLabels(
			file(
				'a.xlsx',
				xlsx([
					HEAD,
					row('', 'Purchased'),
					row('1Z1', 'Refunded'),
					row('1Z2', 'x', 'No'),
					row(9.4e21, 'x')
				])
			)
		);
		expect(got.map((l) => l.problem)).toEqual([
			'it has no tracking number',
			'it was refunded',
			'Pirate Ship says: No',
			'its tracking number is cut short in the file'
		]);
	});

	it('refuses a file of something else', async () => {
		await expect(readLabels(file('a.csv', 'Name,Color\nPLA,Red'))).rejects.toThrow(/tracking/i);
		await expect(readLabels(file('a.xlsx', 'nonsense'))).rejects.toThrow(/read/i);
	});
});

describe('which order a label is for', () => {
	it('goes by name and ZIP code when the file has no order number', () => {
		const m = matchLabels(
			[label()],
			[order(7), order(8, {}, '99999'), order(9, {}, '02134', 'Sam')]
		);
		expect(m.found.map((f) => [f.order.id, f.label.tracking])).toEqual([['o7', '1Z1']]);
		expect(m.ask).toEqual([]);
	});

	it('goes by order number, ours or the shop’s, when the address agrees', () => {
		const other = order(8, { external_ref: '3141' });
		const both = [order(7), other];
		expect(matchLabels([label({ order: '7' })], both).found[0].order.id).toBe('o7');
		expect(matchLabels([label({ order: '3141' })], both).found[0].order.id).toBe('o8');
		// Another shop's #7, for somebody else.
		const m = matchLabels([label({ order: '7', who: ['sam'], zip: '10001' })], both);
		expect(m.found).toEqual([]);
		expect(m.ask[0].why).toMatch(/No order ready to ship/);
	});

	it('asks when more than one fits, or two labels fit one order', () => {
		const m = matchLabels([label()], [order(7), order(8)]);
		expect(m.found).toEqual([]);
		expect(m.ask[0].fits.map((o) => o.number)).toEqual([7, 8]);
		const two = matchLabels([label(), label({ tracking: '1Z2' })], [order(7)]);
		expect(two.found).toEqual([]);
		expect(two.ask).toHaveLength(2);
	});

	it('asks about a label older than the order, or whose own order has shipped', () => {
		const old = matchLabels([label({ made: '2026-11-01' })], [order(7)]);
		expect(old.found).toEqual([]);
		expect(old.ask).toHaveLength(1);
		const gone = order(6, { status: 'shipped', tracking: null });
		const m = matchLabels([label({ order: '6' })], [order(7), gone]);
		expect(m.found).toEqual([]);
		expect(m.ask).toHaveLength(1);
	});

	it('leaves out a label already on a shipped order, and one given twice', () => {
		const gone = order(6, { status: 'shipped', tracking: '1Z1' });
		const m = matchLabels([label(), label()], [order(7), gone]);
		expect(m.found).toEqual([]);
		expect(m.ask).toEqual([]);
		expect(m.done.map((d) => d.order.number)).toEqual([6]);
	});

	it('keeps an order that isn’t shipped, like a pickup, out of it', () => {
		const m = matchLabels(
			[label()],
			[order(7, { delivery_method: 'pickup' }), order(8, { status: 'printing' })]
		);
		expect(m.found).toEqual([]);
		expect(m.open).toEqual([]);
	});
});

describe('what the shipping page gets', () => {
	it('puts an order’s labels together, and the cost only in dollars', () => {
		const o = order(7);
		const euro = order(8, { currency: 'EUR' });
		const got = toShip([
			{ order: o, label: label() },
			{ order: o, label: label({ tracking: '1Z2', cost: 1.1 }) },
			{ order: euro, label: label({ tracking: '1Z3' }) }
		]);
		expect(got.orders.map((x) => x.id)).toEqual(['o7', 'o8']);
		expect(got.labels.o7).toEqual({ carrier: 'UPS', tracking: '1Z1, 1Z2', postage: 7.36 });
		expect(got.labels.o8.postage).toBeNull();
		// One label's cost unknown: the sum would be too low.
		const part = toShip([
			{ order: o, label: label() },
			{ order: o, label: label({ tracking: '1Z2', cost: null }) }
		]);
		expect(part.labels.o7.postage).toBeNull();
	});
});
