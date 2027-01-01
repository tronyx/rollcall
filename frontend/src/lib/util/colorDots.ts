// Which colors of a stock a picture shows, when there isn't room for all.

import type { Spool } from '#lib/api/types.ts';
import { isNeutral, toHsl } from './colorAdvice.ts';
import { NO_COLOR, normalizeHex, swatchLook } from './swatch.ts';

type Lab = [number, number, number];

/** A color in OKLab, where a distance is about how different two look: 100 from black to white. */
function toLab(hex: string): Lab {
	const [r, g, b] = [1, 3, 5].map((i) => {
		const c = parseInt(hex.slice(i, i + 2), 16) / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	});
	const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
	const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
	const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
	return [
		100 * (0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s),
		100 * (1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s),
		100 * (0.0259040371 * l + 0.7827717662 * m - 0.8057319 * s)
	];
}

/** Colors nearer than this look the same as two dots side by side. */
const SAME = 2;

/** How different two filaments look: the biggest difference between their colors, in order. */
function apart(a: Lab[], b: Lab[]): number {
	const n = Math.max(a.length, b.length);
	let most = 0;
	for (let i = 0; i < n; i++) {
		const [x, y] = [a, b].map((c) => c[Math.floor((i * c.length) / n)]);
		most = Math.max(most, Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]));
	}
	return most;
}

/**
 * One spool for each color in `stock`, by color around the wheel with black,
 * white and greys last. With more than `max` colors, the ones that differ
 * most from each other, so that no part of the stock is missing; `more` is
 * how many others there are.
 */
export function colorDots(stock: readonly Spool[], max: number): { dots: Spool[]; more: number } {
	// The spool with the most left stands for its color.
	const left = [...stock]
		.sort((a, b) => b.remaining_weight_g - a.remaining_weight_g)
		.map((spool) => {
			const colors = swatchLook(spool).colors.map((c) => normalizeHex(c.slice(0, 7)) ?? NO_COLOR);
			const hexes = colors.length ? colors : [NO_COLOR];
			return { spool, hex: hexes[0], lab: hexes.map(toLab), gap: Infinity };
		});
	// Each time the one least like all those picked before it, until the rest
	// look like one of them.
	const picked: typeof left = [];
	while (left.length) {
		let next = left[0];
		for (const x of left) if (x.gap > next.gap) next = x;
		if (next.gap < SAME) break;
		picked.push(next);
		for (const x of left) x.gap = Math.min(x.gap, apart(x.lab, next.lab));
	}
	const key = (hex: string) => {
		const c = toHsl(hex);
		if (!c) return 1e6;
		return isNeutral(c) ? 1e5 + (1 - c[2]) : c[0];
	};
	const dots = picked.slice(0, max).sort((a, b) => key(a.hex) - key(b.hex));
	return { dots: dots.map((x) => x.spool), more: picked.length - dots.length };
}
