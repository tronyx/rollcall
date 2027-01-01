// Filament colors as the swatch draws them.

import type { Finish, MultiColor } from '#lib/api/types.ts';
import { MAX_COLORS } from './finish.ts';

/**
 * A color the swatch can draw: `#RGB`, `#RRGGBB` or `#RRGGBBAA`. Anything
 * else, such as a missing or mistyped value, is null and shows as "no color".
 */
export function swatchColor(hex: string | null | undefined): string | null {
	const h = hex?.trim() ?? '';
	return /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(h) ? h : null;
}

/** What a swatch is drawn from: a spool, a filament or a catalog entry has all of it. */
export interface SwatchSource {
	color_hex?: string | null;
	color_hex_secondary?: string | null;
	/** Every color in order. Wins over the two fields above when it has any. */
	color_hexes?: readonly string[] | null;
	multi_color?: MultiColor | null;
	finish?: Finish | null;
	td_value?: number | null;
	color_name?: string | null;
}

export interface SwatchLook {
	/** The colors to draw, in order. Empty when none is known. */
	colors: string[];
	/** `split` shows every color side by side, `gradient` blends them from the hub out. */
	kind: 'none' | 'solid' | 'split' | 'gradient';
	finish: Finish | null;
	/** How much of the color covers what is behind it, 30 to 85. Only for translucent filaments. */
	opacity: number | null;
}

// Filaments sold without a pigment: no hex to show, but not "color unknown".
const CLEAR_NAME = /\b(?:clear|transparent|translucent|crystal)\b/i;
const NATURAL_NAME = /\b(?:natural|nature|neutral|uncolou?red|unpigmented)\b/i;
/** The milky off-white of filament without pigment. */
export const NATURAL_COLOR = '#EDE6D6';
/** A faint cool tint for clear filament, drawn see-through. */
export const CLEAR_COLOR = '#BBD8EA';
/** What a shared picture draws for a filament whose color isn't known. */
export const NO_COLOR = '#64748B';

/**
 * How see-through a translucent filament is drawn, from its TD (HueForge
 * transmission distance): black is about 1, white about 5, clear 10 and up.
 */
export function swatchOpacity(td: number | null | undefined): number {
	if (td == null || !Number.isFinite(td) || td <= 0) return 55;
	return Math.round(Math.min(85, Math.max(30, 100 - td * 7)));
}

/** What to draw for a filament: its colors, how they sit together and its finish. */
export function swatchLook(src: SwatchSource | null | undefined): SwatchLook {
	const listed = (src?.color_hexes ?? []).map(swatchColor).filter((c) => c !== null);
	let colors = listed;
	if (!colors.length) {
		const first = swatchColor(src?.color_hex);
		const second = first ? swatchColor(src?.color_hex_secondary) : null;
		colors = [first, second].filter((c) => c !== null);
	}
	colors = colors.slice(0, MAX_COLORS);
	let finish = src?.finish ?? null;
	let opacity: number | null = null;
	if (!colors.length) {
		const name = src?.color_name ?? '';
		if (CLEAR_NAME.test(name) || (finish === 'translucent' && !NATURAL_NAME.test(name))) {
			colors = [CLEAR_COLOR];
			finish = 'translucent';
			opacity = src?.td_value ? swatchOpacity(src.td_value) : 40;
		} else if (NATURAL_NAME.test(name)) {
			colors = [NATURAL_COLOR];
		}
	}
	if (finish === 'translucent') opacity ??= swatchOpacity(src?.td_value);
	const kind = !colors.length
		? 'none'
		: colors.length === 1
			? 'solid'
			: src?.multi_color === 'gradient'
				? 'gradient'
				: 'split';
	return { colors, kind, finish, opacity };
}

/**
 * The CSS image that fills a swatch of several colors, or null where the one
 * color does. `paint` wraps each color, for the rim and for see-through ones.
 */
export function swatchFill(
	colors: readonly string[],
	kind: SwatchLook['kind'],
	paint: (color: string) => string = (c) => c
): string | null {
	const n = colors.length;
	if (n === 0) return null;
	if (n === 1 || kind === 'solid') {
		const c = paint(colors[0]);
		return `linear-gradient(${c}, ${c})`;
	}
	if (kind === 'gradient') {
		// From just outside the hub to the rim, like filament wound layer on layer.
		const stops = colors.map((c, i) => `${paint(c)} ${Math.round(34 + (62 * i) / (n - 1))}%`);
		return `radial-gradient(closest-side, ${stops.join(', ')})`;
	}
	if (n === 2) {
		return `linear-gradient(135deg, ${paint(colors[0])} 50%, ${paint(colors[1])} 50%)`;
	}
	const stops = colors.map((c, i) => {
		const end = i === n - 1 ? '' : ` ${+(((i + 1) * 100) / n).toFixed(2)}%`;
		return `${paint(c)} 0${end}`;
	});
	return `conic-gradient(from 45deg, ${stops.join(', ')})`;
}

/** The colors of a filament as one list, from the list or the two older fields. */
export function colorList(src: SwatchSource | null | undefined): string[] {
	const listed = (src?.color_hexes ?? []).filter(Boolean);
	if (listed.length) return [...listed];
	return [src?.color_hex, src?.color_hex ? src?.color_hex_secondary : null].filter(
		(c): c is string => !!c
	);
}

/** `#abc`, `abc`, `#aabbcc` or `aabbcc` as `#AABBCC`, the way the server stores it. Null for anything else. */
export function normalizeHex(input: string): string | null {
	const s = input.trim().replace(/^#/, '');
	if (!/^(?:[0-9a-f]{3}|[0-9a-f]{6})$/i.test(s)) return null;
	const full = s.length === 3 ? [...s].map((c) => c + c).join('') : s;
	return `#${full.toUpperCase()}`;
}

/**
 * Hex codes typed or pasted as one line, separated by spaces or commas.
 * Null when any of them isn't a color; an empty line is no colors.
 */
export function parseHexList(text: string): string[] | null {
	const parts = text.split(/[\s,;]+/).filter(Boolean);
	const colors = parts.map(normalizeHex);
	return colors.every((c) => c !== null) ? colors : null;
}
