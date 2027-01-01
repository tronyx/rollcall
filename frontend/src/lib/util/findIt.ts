// "Find it": places to shop for a filament you want more of. Plain links
// to a store's own search; nothing is fetched, and no affiliate tags.

import type { MakerPage } from '#lib/api/types.ts';

/** An Amazon store, by its domain. */
export const AMAZONS = [
	['amazon.com', 'United States'],
	['amazon.ca', 'Canada'],
	['amazon.com.mx', 'Mexico'],
	['amazon.com.br', 'Brazil'],
	['amazon.co.uk', 'United Kingdom'],
	['amazon.de', 'Germany'],
	['amazon.fr', 'France'],
	['amazon.it', 'Italy'],
	['amazon.es', 'Spain'],
	['amazon.nl', 'Netherlands'],
	['amazon.se', 'Sweden'],
	['amazon.pl', 'Poland'],
	['amazon.com.be', 'Belgium'],
	['amazon.com.au', 'Australia'],
	['amazon.co.jp', 'Japan'],
	['amazon.in', 'India'],
	['amazon.sg', 'Singapore'],
	['amazon.ae', 'United Arab Emirates']
] as const;

const AMAZON_KEY = 'rollcall.amazon';

/** The Amazon this browser shops at: amazon.com unless set in Settings. */
export function amazonDomain(): string {
	try {
		const saved = localStorage.getItem(AMAZON_KEY);
		if (saved && AMAZONS.some(([d]) => d === saved)) return saved;
	} catch {
		// No storage: the default.
	}
	return 'amazon.com';
}

export function setAmazonDomain(domain: string) {
	try {
		localStorage.setItem(AMAZON_KEY, domain);
	} catch {
		// Nothing to keep it in.
	}
}

/** Makers' own shops, with their search page; `{q}` is the search. */
const MAKERS: [names: string[], store: string, search: string][] = [
	[
		['bambu lab', 'bambulab', 'bambu'],
		'Bambu Lab store',
		'https://store.bambulab.com/search?q={q}'
	],
	[
		['polymaker', 'polyterra', 'polylite'],
		'Polymaker store',
		'https://shop.polymaker.com/search?q={q}'
	],
	[['esun'], 'eSun store', 'https://esun3dstore.com/search?q={q}'],
	[['sunlu'], 'Sunlu store', 'https://store.sunlu.com/search?q={q}'],
	[['elegoo'], 'Elegoo store', 'https://us.elegoo.com/search?q={q}'],
	[['creality'], 'Creality store', 'https://store.creality.com/search?q={q}'],
	[['anycubic'], 'Anycubic store', 'https://store.anycubic.com/search?q={q}'],
	[['overture'], 'Overture store', 'https://overture3d.com/search?q={q}'],
	[['hatchbox'], 'Hatchbox store', 'https://www.hatchbox3d.com/search?q={q}'],
	[['prusament', 'prusa'], 'Prusa store', 'https://www.prusa3d.com/search/?q={q}'],
	[['inland'], 'Micro Center', 'https://www.microcenter.com/search/search_results.aspx?Ntt={q}'],
	[['atomic'], 'Atomic Filament store', 'https://atomicfilament.com/search?q={q}'],
	[['proto-pasta', 'protopasta'], 'Proto-pasta store', 'https://proto-pasta.com/search?q={q}'],
	[['push plastic'], 'Push Plastic store', 'https://www.pushplastic.com/search?q={q}'],
	[['matterhackers'], 'MatterHackers', 'https://www.matterhackers.com/store/search?q={q}']
];

/** Stores you might have bought from, with their search page. */
const STORES: [names: string[], store: string, search: string][] = [
	[
		['micro center', 'microcenter', 'microcenter.com'],
		'Micro Center',
		'https://www.microcenter.com/search/search_results.aspx?Ntt={q}'
	],
	[
		['best buy', 'bestbuy', 'bestbuy.com'],
		'Best Buy',
		'https://www.bestbuy.com/site/searchpage.jsp?st={q}'
	],
	[['walmart', 'walmart.com'], 'Walmart', 'https://www.walmart.com/search?q={q}'],
	[['target', 'target.com'], 'Target', 'https://www.target.com/s?searchTerm={q}'],
	[['costco', 'costco.com'], 'Costco', 'https://www.costco.com/CatalogSearch?keyword={q}'],
	[['newegg', 'newegg.com'], 'Newegg', 'https://www.newegg.com/p/pl?d={q}'],
	[['ebay', 'ebay.com'], 'eBay', 'https://www.ebay.com/sch/i.html?_nkw={q}'],
	[
		['aliexpress', 'aliexpress.com'],
		'AliExpress',
		'https://www.aliexpress.com/wholesale?SearchText={q}'
	],
	[
		['matterhackers', 'matterhackers.com'],
		'MatterHackers',
		'https://www.matterhackers.com/store/search?q={q}'
	],
	[['3djake', '3djake.com'], '3DJake', 'https://www.3djake.com/search?keywords={q}']
];

export type ShopLink = { label: string; href: string; note?: string };

export type FindWhat = {
	/** What to search for, such as "Bambu Lab PLA Basic Jade White". */
	terms: string;
	/** The maker, to offer its own shop. */
	brand?: string | null;
	/** Where it was bought last, to offer that store. */
	vendor?: string | null;
	/** The product page it was added from. */
	sourceUrl?: string | null;
	/** Its page on its maker's own site, when known. */
	makerPage?: MakerPage | null;
};

function norm(s: string): string {
	return s
		.trim()
		.toLowerCase()
		.replace(/^www\./, '');
}

function find(list: typeof MAKERS, name: string | null | undefined, prefix = false) {
	if (!name) return null;
	const n = norm(name);
	return (
		list.find(([names]) =>
			names.some((k) => (prefix ? n === k || n.startsWith(k + ' ') : n === k))
		) ?? null
	);
}

function fill(search: string, terms: string): string {
	return search.replace('{q}', encodeURIComponent(terms));
}

/** Where to shop for a filament: its product page, its maker's page for it, Amazon, its maker, the store it came from, and a price comparison. */
export function shopLinks(what: FindWhat, amazon = amazonDomain()): ShopLink[] {
	const terms = what.terms.replace(/\s+/g, ' ').trim();
	const out: ShopLink[] = [];
	const url = what.sourceUrl?.trim();
	if (url && /^https?:\/\//i.test(url)) {
		let host = '';
		try {
			host = new URL(url).hostname.replace(/^www\./, '');
		} catch {
			// Not a link after all.
		}
		if (host) out.push({ label: 'The product page', href: url, note: host });
	}
	const page = what.makerPage;
	if (page && page.url !== out[0]?.href) {
		out.push({
			label: "Maker's page",
			href: page.url,
			note: page.this_color ? 'this color' : 'choose the color there'
		});
	}
	const pages = out.length;
	out.push({
		label: 'Amazon',
		href: `https://www.${amazon}/s?k=${encodeURIComponent(terms)}`,
		note: amazon
	});
	const maker = find(MAKERS, what.brand, false) ?? find(MAKERS, terms, true);
	if (maker) out.push({ label: maker[1], href: fill(maker[2], terms) });
	const store = find(STORES, what.vendor) ?? find(MAKERS, what.vendor);
	if (store)
		out.push({ label: store[1], href: fill(store[2], terms), note: 'where you bought it' });
	out.push({
		label: 'Compare prices',
		href: `https://www.google.com/search?tbm=shop&q=${encodeURIComponent(terms)}`,
		note: 'Google Shopping'
	});
	// One search per store: a maker's shop that is also where you bought it is listed once.
	const seen = new Set<string>();
	return out.filter((l, i) => {
		if (i < pages) return true;
		const host = new URL(l.href).hostname;
		if (seen.has(host)) return false;
		seen.add(host);
		return true;
	});
}

/** The words to search for a spool: brand, product line (or material) and color. */
export function spoolTerms(s: {
	brand_name: string;
	material_code: string;
	product_name: string | null;
	color_name: string;
}): string {
	const product = s.product_name?.trim();
	// A product line usually names its material ("PLA Basic"); add it when it doesn't.
	const line =
		product && product.toLowerCase().includes(s.material_code.toLowerCase())
			? product
			: [s.material_code, product].filter(Boolean).join(' ');
	return [s.brand_name, line, s.color_name].filter(Boolean).join(' ');
}
