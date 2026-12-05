// Filament colors as the swatch draws them.

/**
 * A color the swatch can draw: `#RGB`, `#RRGGBB` or `#RRGGBBAA`. Anything
 * else, such as a missing or mistyped value, is null and shows as "no color".
 */
export function swatchColor(hex: string | null | undefined): string | null {
	const h = hex?.trim() ?? '';
	return /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(h) ? h : null;
}
