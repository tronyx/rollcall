// What orders are sent in: a package's size in a line, and what an order
// should weigh.
import type { Order, Package, Product } from '#lib/api/types.ts';

/** Such as `8 × 6.5 × 4 in`; a flat one has two sides. */
export function sizeText(p: Pick<Package, 'length_in' | 'width_in' | 'height_in'>): string {
	const sides = [p.length_in, p.width_in, p.height_in].filter((s) => s != null);
	return `${sides.join(' × ')} in`;
}

/** What an order should weigh packed, in ounces: each item's product by its
 * pieces, and the package. Null when a product's weight isn't known, as a
 * part of the weight would buy too little postage. */
export function packedWeight(
	o: Pick<Order, 'items'>,
	products: Product[],
	pack: Package | undefined
): number | null {
	if (!o.items.length) return null;
	let oz = pack?.weight_oz ?? 0;
	for (const i of o.items) {
		const product = products.find((p) => p.options.some((x) => x.id === i.product_option_id));
		if (!product?.weight_oz) return null;
		oz += product.weight_oz * i.quantity;
	}
	return Math.round(oz * 100) / 100;
}
