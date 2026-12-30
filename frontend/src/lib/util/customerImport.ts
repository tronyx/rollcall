// Customers from another app's file: which of its columns is which, and
// each row as a customer to add.
import type { NewCustomer } from '#lib/api/types.ts';
import { countries, countryName } from '#lib/util/countries.ts';
import { guessColumns, unguard } from '#lib/util/tableFile.ts';

export type CustomerColumn =
	| 'name'
	| 'first_name'
	| 'last_name'
	| 'company'
	| 'email'
	| 'phone'
	| 'line1'
	| 'line2'
	| 'city'
	| 'region'
	| 'postal_code'
	| 'country'
	| 'tags'
	| 'notes';
export type CustomerMap = Partial<Record<CustomerColumn, string>>;

/** The columns to match by hand, with what to call them. */
export const CUSTOMER_COLUMNS: { column: CustomerColumn; label: string }[] = [
	{ column: 'name', label: 'Name' },
	{ column: 'first_name', label: 'First name' },
	{ column: 'last_name', label: 'Last name' },
	{ column: 'company', label: 'Company' },
	{ column: 'email', label: 'Email' },
	{ column: 'phone', label: 'Phone' },
	{ column: 'line1', label: 'Street address' },
	{ column: 'line2', label: 'Address line 2' },
	{ column: 'city', label: 'City' },
	{ column: 'region', label: 'State or region' },
	{ column: 'postal_code', label: 'ZIP or postal code' },
	{ column: 'country', label: 'Country' },
	{ column: 'tags', label: 'Tags' },
	{ column: 'notes', label: 'Notes' }
];

/** What each might be called in someone else's file. */
const NAMES: [CustomerColumn, string[]][] = [
	['first_name', ['first name', 'firstname', 'given name']],
	['last_name', ['last name', 'lastname', 'surname', 'family name']],
	['company', ['company', 'company name', 'business', 'business name', 'organization']],
	['name', ['name', 'full name', 'customer', 'customer name', 'contact name', 'display name']],
	['email', ['email', 'e mail', 'email address', 'e mail address']],
	['phone', ['phone', 'phone number', 'telephone', 'mobile', 'tel']],
	['line2', ['address 2', 'address2', 'address line 2', 'line2', 'street 2', 'apartment', 'suite']],
	[
		'line1',
		[
			'address 1',
			'address1',
			'address line 1',
			'line1',
			'street 1',
			'street address',
			'street',
			'address'
		]
	],
	['city', ['city', 'town']],
	['region', ['state', 'region', 'province', 'county', 'province code']],
	['postal_code', ['zip', 'zip code', 'zipcode', 'postal code', 'postcode', 'post code']],
	['country', ['country', 'country code']],
	['tags', ['tags', 'tag', 'groups', 'labels']],
	['notes', ['notes', 'note', 'comment', 'comments', 'memo']]
];

/** A first guess at which of the file's columns is which. */
export function guessCustomerColumns(headers: string[]): CustomerMap {
	const map = guessColumns(headers, NAMES);
	// "Default Address Name" beside a first and last name says nothing more.
	if (map.first_name && map.name && !/^\s*(full |customer )?name\s*$/i.test(map.name))
		delete map.name;
	return map;
}

const NICKNAMES: Record<string, string> = {
	usa: 'US',
	'u.s.': 'US',
	'u.s.a.': 'US',
	'united states of america': 'US',
	uk: 'GB',
	'great britain': 'GB',
	england: 'GB',
	scotland: 'GB',
	wales: 'GB'
};

let codes: Map<string, string> | null = null;

/** A country as its name and code, or as it was written if it's not one. */
function country(v: string): { country?: string; country_code?: string } {
	if (!v) return {};
	codes ??= new Map(
		countries().flatMap((c) => [
			[c.name.toLowerCase(), c.code],
			[c.code.toLowerCase(), c.code]
		])
	);
	const t = v.toLowerCase();
	const code = NICKNAMES[t] ?? codes.get(t);
	return code ? { country: countryName(code), country_code: code } : { country: v };
}

/** The file's rows as customers to add, with how many had no name, company
 * or email and were left out, and how many addresses had no street. */
export function toCustomers(rows: Record<string, string>[], map: CustomerMap) {
	const customers: NewCustomer[] = [];
	let nameless = 0;
	let streetless = 0;
	for (const r of rows) {
		const c = (column: CustomerColumn) => {
			const h = map[column];
			return h ? unguard((r[h] ?? '').trim()).trim() : '';
		};
		// Shopify, for one, writes a ZIP as '02139 so a spreadsheet keeps its 0.
		const text = (column: CustomerColumn) => c(column).replace(/^'/, '');
		const company = c('company');
		const email = c('email');
		const name =
			c('name') || [c('first_name'), c('last_name')].filter(Boolean).join(' ') || company || email;
		if (!name) {
			nameless++;
			continue;
		}
		const place = {
			line2: c('line2') || undefined,
			city: c('city') || undefined,
			region: c('region') || undefined,
			postal_code: text('postal_code') || undefined
		};
		const line1 = c('line1');
		if (!line1 && Object.values(place).some(Boolean)) streetless++;
		const tags = c('tags')
			.split(/[;,]/)
			.map((t) => t.trim())
			.filter(Boolean);
		customers.push({
			name,
			kind: company ? 'business' : 'person',
			company: company || undefined,
			email: email || undefined,
			phone: text('phone') || undefined,
			notes: c('notes') || undefined,
			tags,
			addresses: line1
				? [{ label: company ? 'Business' : 'Home', line1, ...place, ...country(c('country')) }]
				: []
		});
	}
	return { customers, nameless, streetless };
}
