import { describe, expect, it } from 'vitest';
import { addressParts, countries, countryName, searchCountries } from './countries.ts';

describe('countries', () => {
	it('names a code', () => {
		expect(countryName('us')).toBe('United States');
		expect(countryName('GB')).toBe('United Kingdom');
	});

	it('finds one by its name, any word of it, or its code', () => {
		const all = countries();
		expect(searchCountries(all, 'kingdom').map((c) => c.code)).toContain('GB');
		expect(searchCountries(all, 'gb').map((c) => c.code)).toEqual(['GB']);
		expect(searchCountries(all, 'germ').map((c) => c.code)).toEqual(['DE']);
	});

	it('says what an address part is called there', () => {
		expect(addressParts('US')).toEqual({ region: 'State', postal: 'ZIP code' });
		expect(addressParts('GB').postal).toBe('Postcode');
		expect(addressParts(null).region).toBe('State or region');
	});
});
