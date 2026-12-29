// What the Products pages show and send: a product's prices in a line,
// whether it matches a search, and its form.
import type { NewOrderLine, NewProduct, Product, ProductOption } from '#lib/api/types.ts';
import { money } from './format.ts';

/** A number box: null while it's empty. */
type Typed = number | null;

export interface OptionDraft {
	id: string | null;
	name: string;
	sku: string;
	filament_id: string | null;
	price: Typed;
	quantity_prices: { from: Typed; price: Typed }[];
}

export interface ProductDraft {
	name: string;
	model_id: string | null;
	plates: Typed;
	pieces_per_plate: Typed;
	currency: string;
	notes: string;
	version: number | null;
	options: OptionDraft[];
}

export function blankOption(price: Typed = null): OptionDraft {
	return { id: null, name: '', sku: '', filament_id: null, price, quantity_prices: [] };
}

export function blankProduct(currency: string): ProductDraft {
	return {
		name: '',
		model_id: null,
		plates: 1,
		pieces_per_plate: 1,
		currency,
		notes: '',
		version: null,
		options: [blankOption()]
	};
}

export function toProductDraft(p: Product): ProductDraft {
	return {
		name: p.name,
		model_id: p.model_id ?? null,
		plates: p.plates,
		pieces_per_plate: p.pieces_per_plate,
		currency: p.currency,
		notes: p.notes ?? '',
		version: p.version,
		options: p.options.map((o) => ({
			id: o.id,
			name: o.name ?? '',
			sku: o.sku ?? '',
			filament_id: o.filament_id ?? null,
			price: o.price,
			quantity_prices: o.quantity_prices.map((b) => ({ ...b }))
		}))
	};
}

/** The form as it's sent: numbers as numbers, blanks as nothing. */
export function productBody(d: ProductDraft): NewProduct {
	return {
		name: d.name.trim(),
		model_id: d.model_id || null,
		plates: Number(d.plates) || 1,
		pieces_per_plate: Number(d.pieces_per_plate) || 1,
		currency: d.currency.trim() || null,
		notes: d.notes.trim() || null,
		version: d.version,
		options: d.options.map((o) => ({
			id: o.id,
			name: o.name.trim() || null,
			sku: o.sku.trim() || null,
			filament_id: o.filament_id || null,
			price: Number(o.price) || 0,
			quantity_prices: o.quantity_prices.map((b) => ({
				from: Number(b.from) || 0,
				price: Number(b.price) || 0
			}))
		}))
	};
}

/** What's still wrong with the form, or null when it can be saved. */
export function productProblem(d: ProductDraft): string | null {
	if (!d.name.trim()) return 'Give the product a name.';
	const names = new Set<string>();
	for (const o of d.options) {
		const name = o.name.trim();
		if (!name && d.options.length > 1) return 'Give each option a name, such as its color.';
		if (name && names.has(name.toLowerCase())) return `Two options are both called ${name}.`;
		names.add(name.toLowerCase());
		const which = name || 'the product';
		if (o.price === null) return `Set a price for ${which}.`;
		const from = new Set<number>();
		for (const b of o.quantity_prices) {
			if (!Number.isInteger(b.from) || (b.from ?? 0) < 2)
				return `A quantity price of ${which} starts at 2 or more pieces.`;
			if (b.price === null) return `Set each quantity price of ${which}, or remove it.`;
			if (from.has(b.from!)) return `${b.from} pieces is there twice for ${which}.`;
			from.add(b.from!);
		}
	}
	return null;
}

/** Its price, or from the lowest to the highest of its options. */
export function priceRange(p: Product): string {
	const all = p.options.map((o) => o.price);
	const [low, high] = [Math.min(...all), Math.max(...all)];
	return low === high
		? money(low, p.currency)
		: `${money(low, p.currency)} – ${money(high, p.currency)}`;
}

/** How it's printed, unless that's one piece on one plate. */
export function printedAs(p: Pick<Product, 'plates' | 'pieces_per_plate'>): string {
	if (p.pieces_per_plate > 1) return `${p.pieces_per_plate} per plate`;
	return p.plates > 1 ? `${p.plates} plates each` : '';
}

const optionWords = (o: ProductOption) => [o.name, o.sku, o.filament_name];

/** Every word somewhere in its name, model, notes or options. */
export function productMatches(p: Product, q: string): boolean {
	const hay = [p.name, p.model_name, p.notes, ...p.options.flatMap(optionWords)]
		.filter(Boolean)
		.join(' ')
		.toLowerCase();
	return q
		.toLowerCase()
		.split(/\s+/)
		.every((w) => hay.includes(w));
}

/** One option of a product, as an order's item is sold from it. */
export interface ProductChoice {
	id: string;
	product: Product;
	option: ProductOption;
}

/** Every option there is to sell: an archived product's only when `used`. */
export function productChoices(
	products: Product[],
	used: ReadonlySet<string> = new Set()
): ProductChoice[] {
	return products.flatMap((product) =>
		product.options
			.filter((o) => !product.archived_at || used.has(o.id))
			.map((option) => ({ id: option.id, product, option }))
	);
}

/** What an item sold from it is called: "Dragon, Blue". */
export function itemName(c: ProductChoice): string {
	return c.option.name ? `${c.product.name}, ${c.option.name}` : c.product.name;
}

/** The price of each piece when someone buys so many. */
export function priceAt(o: ProductOption, quantity: number | null | undefined): number {
	let price = o.price;
	for (const b of o.quantity_prices) if ((quantity ?? 0) >= b.from) price = b.price;
	return price;
}

const sameCurrency = (c: ProductChoice, currency: string | null | undefined) =>
	c.product.currency === (currency || 'USD').trim().toUpperCase();

/** The product's price for an item of an order in `currency`, if it has one. */
export function productPrice(
	item: NewOrderLine,
	c: ProductChoice | null | undefined,
	currency: string | null | undefined
): number | null {
	return c && sameCurrency(c, currency) ? priceAt(c.option, item.quantity) : null;
}

/**
 * Sells an item from a product: how it's printed and its SKU come from the
 * product. A name or price that isn't from the product it was sold from
 * before is the order's own, such as Etsy's, and stays.
 */
export function fillItem(
	item: NewOrderLine,
	to: ProductChoice,
	from: ProductChoice | null | undefined,
	currency: string | null | undefined
) {
	const { product, option } = to;
	const price = Number(item.unit_price) || 0;
	if (!price || price === productPrice(item, from, currency))
		item.unit_price = productPrice(item, to, currency) ?? price;
	const name = item.description.trim();
	if (!name || (from && name === itemName(from))) item.description = itemName(to);
	if (option.sku) item.sku = option.sku;
	else if (from && item.sku === from.option.sku) item.sku = '';
	if (product.model_id) item.model_id = product.model_id;
	if (option.filament_id) item.filament_id = option.filament_id;
	item.plates = product.plates;
	item.product_option_id = option.id;
}

/** A new quantity, and its price while the price is still the product's. */
export function quantityChanged(
	item: NewOrderLine,
	quantity: number | null,
	c: ProductChoice | null | undefined,
	currency: string | null | undefined
) {
	const follows = Number(item.unit_price) === productPrice(item, c, currency);
	// An emptied box is null until a number is typed in it.
	item.quantity = quantity as number;
	const price = productPrice(item, c, currency);
	if (follows && price !== null) item.unit_price = price;
}
