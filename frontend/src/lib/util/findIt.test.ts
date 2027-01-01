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

	it("offers the maker's page after your own, and says if it is this color", () => {
		const what = {
			terms: 'Sunlu PLA Black',
			brand: 'Sunlu',
			makerPage: { url: 'https://store.sunlu.com/products/pla?variant=1', this_color: true }
		};
		const links = shopLinks({ ...what, sourceUrl: 'https://example.com/pla' }, 'amazon.com');
		expect(links.map((l) => l.label)).toEqual([
			'The product page',
			"Maker's page",
			'Amazon',
			'Sunlu store',
			'Compare prices'
		]);
		expect(links[1]).toMatchObject({ href: what.makerPage.url, note: 'this color' });
		const page = { url: 'https://store.sunlu.com/products/pla', this_color: false };
		expect(shopLinks({ ...what, makerPage: page })[0].note).toBe('choose the color there');
		// The same page as your own is listed once.
		const same = shopLinks({ ...what, sourceUrl: what.makerPage.url });
		expect(same.map((l) => l.label)).not.toContain("Maker's page");
	});

	it('leaves out a store it has no search for', () => {
		const links = shopLinks({ terms: 'Acme PLA Red', brand: 'Acme', vendor: 'A friend' });
		expect(links.map((l) => l.label)).toEqual(['Amazon', 'Compare prices']);
	});
});
