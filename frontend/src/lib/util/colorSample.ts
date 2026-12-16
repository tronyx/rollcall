// A filament's color from the camera: the average of a small square in the
// middle of the frame. Only roughly the color: the light and the camera
// change it.

const toLinear = (v: number) => {
	const c = v / 255;
	return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
};

const toByte = (l: number) => {
	const c = l <= 0.0031308 ? l * 12.92 : 1.055 * l ** (1 / 2.4) - 0.055;
	return Math.round(Math.min(1, Math.max(0, c)) * 255);
};

const hex2 = (n: number) => n.toString(16).padStart(2, '0').toUpperCase();

/**
 * The average of RGBA pixels (as `getImageData` gives them) as `#RRGGBB`,
 * averaged in light rather than in the numbers, as the eye mixes them. Null
 * with no pixels.
 */
export function averageHex(rgba: ArrayLike<number>): string | null {
	const n = Math.floor(rgba.length / 4);
	if (!n) return null;
	const sum = [0, 0, 0];
	for (let i = 0; i < n * 4; i += 4) {
		sum[0] += toLinear(rgba[i]);
		sum[1] += toLinear(rgba[i + 1]);
		sum[2] += toLinear(rgba[i + 2]);
	}
	return '#' + sum.map((s) => hex2(toByte(s / n))).join('');
}

/**
 * The colors with a scanned one in: it becomes the color, or the first of
 * several. It never adds one, so a scan can't make a filament two-colored.
 */
export function withScanned(colors: string[], hex: string): string[] {
	return [hex, ...colors.slice(1)];
}

/** A square in the middle of a frame, `part` of its shorter side across (at least 2 pixels). */
export function centerSquare(
	width: number,
	height: number,
	part: number
): { x: number; y: number; size: number } | null {
	if (width < 2 || height < 2) return null;
	const size = Math.max(2, Math.round(Math.min(width, height) * part));
	return { x: Math.floor((width - size) / 2), y: Math.floor((height - size) / 2), size };
}
