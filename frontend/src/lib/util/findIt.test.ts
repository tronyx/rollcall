import { describe, expect, it } from 'vitest';
import { shopLinks, spoolTerms } from './findIt.ts';

describe('find it', () => {
	it('searches for brand, product line and color', () => {
		expect(
			spoolTerms({
				brand_name: 'Bambu Lab',
				material_code: 'PLA',
				product_name: 'PLA Basic',
				color_name: 'Jade White'
			})
		).toBe('Bambu Lab PLA Basic Jade White');
		expect(
			spoolTerms({
				brand_name: 'eSun',
				material_code: 'PETG',
				product_name: null,
				color_name: 'Black'
			})
		).toBe('eSun PETG Black');
	});

	it('offers the product page, Amazon, the maker, the store and a comparison', () => {
		const links = shopLinks(
			{
				terms: 'Bambu Lab PLA Basic Jade White',
				brand: 'Bambu Lab',
				vendor: 'Micro Center',
				sourceUrl: 'https://us.store.bambulab.com/products/pla-basic'
			},
			'amazon.ca'
		);
		expect(links.map((l) => l.label)).toEqual([
			'The product page',
			'Amazon',
			'Bambu Lab store',
			'Micro Center',
			'Compare prices'
		]);
		expect(links[1].href).toBe(
			'https://www.amazon.ca/s?k=Bambu%20Lab%20PLA%20Basic%20Jade%20White'
		);
	});

	it('finds the maker from the name, and lists a store once', () => {
		const links = shopLinks({ terms: 'Inland PLA Black', vendor: 'microcenter.com' }, 'amazon.com');
		expect(links.map((l) => l.label)).toEqual(['Amazon', 'Micro Center', 'Compare prices']);
	});

	it('leaves out a store it has no search for', () => {
		const links = shopLinks({ terms: 'Acme PLA Red', brand: 'Acme', vendor: 'A friend' });
		expect(links.map((l) => l.label)).toEqual(['Amazon', 'Compare prices']);
	});
});
