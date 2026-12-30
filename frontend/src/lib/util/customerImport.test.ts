import { describe, expect, it } from 'vitest';
import { guessCustomerColumns, toCustomers } from './customerImport.ts';
import { parseCsv, readFile } from './tableFile.ts';

function read(csv: string) {
	const f = readFile('customers.csv', csv);
	const map = guessCustomerColumns(f.headers);
	return { map, ...toCustomers(f.rows, map) };
}

describe('customers from a file', () => {
	it("reads another shop's export: names in two columns, and an address", () => {
		const { map, customers, nameless, streetless } = read(
			[
				'First Name,Last Name,Email,Accepts Email Marketing,Default Address Company,Default Address Address1,Default Address Address2,Default Address City,Default Address Province Code,Default Address Country Code,Default Address Zip,Phone,Tags,Note',
				'Dana,Reed,dana@example.com,yes,,1 Elm St,Apt 5,Austin,TX,US,78704,555-0100,"VIP, local",Likes blue',
				'Jo,Park,jo@example.com,no,Maple & Co.,,,Portland,OR,US,,,,'
			].join('\n')
		);
		expect(map).toMatchObject({ first_name: 'First Name', email: 'Email' });
		expect(map.name).toBeUndefined();
		expect(customers[0]).toEqual({
			name: 'Dana Reed',
			kind: 'person',
			email: 'dana@example.com',
			phone: '555-0100',
			notes: 'Likes blue',
			tags: ['VIP', 'local'],
			addresses: [
				{
					label: 'Home',
					line1: '1 Elm St',
					line2: 'Apt 5',
					city: 'Austin',
					region: 'TX',
					postal_code: '78704',
					country: 'United States',
					country_code: 'US'
				}
			]
		});
		// A company makes a business, with the person to deal with there. An
		// address with no street can't be saved, and is counted.
		expect(customers[1]).toMatchObject({
			name: 'Jo Park',
			kind: 'business',
			company: 'Maple & Co.'
		});
		expect(customers[1].addresses).toEqual([]);
		expect({ nameless, streetless }).toEqual({ nameless: 0, streetless: 1 });
	});

	it("takes off the ' a file puts before a ZIP or phone number to keep it as text", () => {
		const { customers } = read(
			[
				'Name,Phone,Address,Zip',
				"Dana,'555-0100,1 Elm St,'02139",
				"O'Neil,,'Round House,K1A 0B1"
			].join('\n')
		);
		expect(customers[0].phone).toBe('555-0100');
		expect(customers[0].addresses?.[0].postal_code).toBe('02139');
		expect(customers[1].name).toBe("O'Neil");
		expect(customers[1].addresses?.[0]).toMatchObject({
			line1: "'Round House",
			postal_code: 'K1A 0B1'
		});
	});

	it("reads Rollcall's own download", () => {
		const { customers } = read(
			[
				'name,kind,company,email,phone,ships_to,orders,last_ordered_on,spent,owed,tags,notes,added_on,archived_on',
				'Dana,person,,dana@example.com,\'+1 555,"1 Elm St, Austin",2,2026-12-01,35 USD,,local; vip,\'=hi,2026-11-01,'
			].join('\n')
		);
		expect(customers).toEqual([
			{
				name: 'Dana',
				kind: 'person',
				email: 'dana@example.com',
				phone: '+1 555',
				notes: '=hi',
				tags: ['local', 'vip'],
				addresses: []
			}
		]);
	});

	it('tells countries by name, code or nickname, and keeps ones it does not know', () => {
		const { customers } = read(
			'Name,Street,Country\nA,1 St,germany\nB,1 St,UK\nC,1 St,usa\nD,1 St,Narnia\nE,1 St,\n'
		);
		expect(customers.map((c) => [c.addresses![0].country, c.addresses![0].country_code])).toEqual([
			['Germany', 'DE'],
			['United Kingdom', 'GB'],
			['United States', 'US'],
			['Narnia', undefined],
			[undefined, undefined]
		]);
	});

	it('goes by the company, then the email, and leaves out rows with none', () => {
		const { customers, nameless } = read(
			'Name,Company,Email,Notes\n,Maple & Co.,,\n,,lee@example.com,\n,,,just a note\n'
		);
		expect(customers.map((c) => c.name)).toEqual(['Maple & Co.', 'lee@example.com']);
		expect(nameless).toBe(1);
	});
});

describe('files with other separators', () => {
	it('reads cells parted by semicolons or tabs', () => {
		expect(parseCsv('Name;City\n"Reed; Dana";Bonn\n')).toEqual([
			['Name', 'City'],
			['Reed; Dana', 'Bonn']
		]);
		expect(parseCsv('Name\tCity\nDana\tBonn, West\n')[1]).toEqual(['Dana', 'Bonn, West']);
	});
});
