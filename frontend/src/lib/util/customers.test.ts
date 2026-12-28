import { describe, expect, it } from 'vitest';
import type { Customer } from '#lib/api/types.ts';
import {
	blankTax,
	cleanTax,
	taxText,
	customerMatches,
	CUSTOMER_VIEWS,
	inCustomerView,
	sortCustomers,
	contactOf,
	customerName,
	allTags,
	hasTag,
	splitTags
} from './customers.ts';

function c(over: Partial<Customer>): Customer {
	return {
		id: 'c',
		name: 'Pat',
		email: null,
		phone: null,
		notes: null,
		addresses: [],
		tags: [],
		created_at: '2026-12-01T10:00:00Z',
		archived_at: null,
		order_count: 0,
		open_orders: 0,
		last_ordered_on: null,
		spent: {},
		paid: {},
		owed: {},
		...over
	} as Customer;
}

describe('customer views', () => {
	it('keeps archived customers to their own view', () => {
		const old = c({ archived_at: '2026-11-01T10:00:00Z', owed: { USD: 5 } });
		expect(CUSTOMER_VIEWS.filter((v) => inCustomerView(old, v.id)).map((v) => v.id)).toEqual([
			'archived'
		]);
	});

	it('sorts out who owes money and who has an order open', () => {
		const owes = c({ owed: { USD: 5 } });
		const open = c({ open_orders: 1 });
		expect(inCustomerView(owes, 'owes')).toBe(true);
		expect(inCustomerView(open, 'owes')).toBe(false);
		expect(inCustomerView(open, 'open')).toBe(true);
		expect(inCustomerView(owes, 'all')).toBe(true);
	});
});

describe('customer search', () => {
	const sam = c({
		name: 'Sam Rivera',
		email: 'sam@example.com',
		phone: '555-0142',
		addresses: [
			{
				id: 'a',
				customer_id: 'c',
				label: 'Home',
				recipient: null,
				line1: '12 Maple St',
				line2: null,
				city: 'Portland',
				region: 'OR',
				postal_code: '97201',
				country: null,
				country_code: 'US',
				ships_default: true,
				bills_default: true
			}
		]
	});

	it('finds by name, email and address, every word', () => {
		expect(customerMatches(sam, 'sam portland')).toBe(true);
		expect(customerMatches(sam, 'example.com')).toBe(true);
		expect(customerMatches(sam, 'sam seattle')).toBe(false);
	});

	it('finds a phone number however it is typed', () => {
		expect(customerMatches(sam, '5550142')).toBe(true);
		expect(customerMatches(sam, '(555) 0142')).toBe(true);
		expect(customerMatches(sam, '5559999')).toBe(false);
	});
});

describe('customer sorting', () => {
	const a = c({ id: 'a', name: 'alice', last_ordered_on: '2026-10-01', owed: { USD: 5 } });
	const b = c({ id: 'b', name: 'Bob', last_ordered_on: '2026-12-01' });
	const z = c({ id: 'z', name: 'Zed', owed: { USD: 50 } });

	it('by name, without minding case', () => {
		expect(sortCustomers([z, b, a], 'name').map((x) => x.id)).toEqual(['a', 'b', 'z']);
	});

	it('by latest order, those with none last', () => {
		expect(sortCustomers([z, a, b], 'last').map((x) => x.id)).toEqual(['b', 'a', 'z']);
	});

	it('by most owed', () => {
		expect(sortCustomers([b, a, z], 'owed').map((x) => x.id)).toEqual(['z', 'a', 'b']);
	});
});

describe('a business customer', () => {
	const maple = {
		name: 'Jo Park',
		kind: 'business' as const,
		company: 'Maple & Co.'
	};

	it('goes by the business, with the person to deal with there', () => {
		expect(customerName(maple)).toBe('Maple & Co.');
		expect(contactOf(maple)).toBe('Jo Park');
		expect(contactOf({ ...maple, name: 'Maple & Co.' })).toBeNull();
		expect(customerName({ name: 'Robin', kind: 'person', company: null })).toBe('Robin');
		expect(contactOf({ name: 'Robin', kind: 'person', company: null })).toBeNull();
	});
});

describe('tags', () => {
	it('come from what is typed, each once, and are found by a search', () => {
		expect(splitTags(' wholesale, School,, wholesale ,')).toEqual(['wholesale', 'School']);
		expect(customerMatches(c({ tags: ['Wholesale'] }), 'wholesale')).toBe(true);
	});

	it('are listed once each, with how many customers have them', () => {
		const list = [
			c({ id: 'a', tags: ['school', 'Wholesale'] }),
			c({ id: 'b', tags: ['wholesale'] }),
			c({ id: 'c', tags: [] })
		];
		expect(allTags(list)).toEqual([
			{ tag: 'school', count: 1 },
			{ tag: 'Wholesale', count: 2 }
		]);
		expect(hasTag(list[1], 'WHOLESALE')).toBe(true);
		expect(hasTag(list[2], 'school')).toBe(false);
	});
});

describe("a customer's tax", () => {
	it('sends empty fields as nothing, and no exemption unless exempt', () => {
		expect(
			cleanTax({
				...blankTax(),
				status: 'exempt',
				exempt_reason: 'resale',
				exempt_region: ' TX ',
				exempt_certificate: '',
				exempt_until: '',
				tax_id: ''
			})
		).toEqual({
			...blankTax(),
			status: 'exempt',
			exempt_reason: 'resale',
			exempt_region: 'TX'
		});
		expect(
			cleanTax({ ...blankTax(), exempt_reason: 'resale', exempt_region: 'TX', tax_id: ' 12 ' })
		).toEqual({ ...blankTax(), tax_id: '12' });
	});

	it('says in a line whether they pay it', () => {
		expect(taxText(blankTax())).toBeNull();
		expect(taxText({ ...blankTax(), tax_id: '12-3456789' })).toBe('Tax ID 12-3456789');
		expect(
			taxText({
				...blankTax(),
				status: 'exempt',
				exempt_reason: 'resale',
				exempt_region: 'TX',
				exempt_certificate: '4471',
				exempt_until: '2027-06-30'
			})
		).toBe('Tax exempt: buys to resell, in TX, certificate 4471, until Jun 30, 2027');
		expect(taxText({ ...blankTax(), status: 'reverse_charge', tax_id: 'DE123456789' })).toBe(
			'Reverse charge · Tax ID DE123456789'
		);
	});
});
