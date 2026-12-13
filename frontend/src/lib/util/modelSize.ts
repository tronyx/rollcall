// How big a model is, and which printers it fits on.

type Sized = { size_x_mm: number | null; size_y_mm: number | null; size_z_mm: number | null };
type Builds = { build_x_mm: number | null; build_y_mm: number | null; build_z_mm: number | null };

/** Width (the longer side), depth and height in mm. */
export type Size = [number, number, number];

/** The largest of each side over a model's files, or null when none was measured. */
export function modelSize(files: Sized[]): Size | null {
	const sized = files.filter(
		(f) => f.size_x_mm != null && f.size_y_mm != null && f.size_z_mm != null
	);
	if (!sized.length) return null;
	return [
		Math.max(...sized.map((f) => f.size_x_mm as number)),
		Math.max(...sized.map((f) => f.size_y_mm as number)),
		Math.max(...sized.map((f) => f.size_z_mm as number))
	];
}

/** `120 × 80 × 45 mm`. */
export function sizeLine(s: Size): string {
	return `${s.map((v) => Number(v.toFixed(1))).join(' × ')} mm`;
}

/** The printers with a build volume a model fits in, turned either way on
 * the plate, and the ones it's too big for. Printers without one are left out. */
export function fitsOn<P extends Builds>(s: Size, printers: P[]): { fits: P[]; tooBig: P[] } {
	const fits: P[] = [];
	const tooBig: P[] = [];
	for (const p of printers) {
		if (p.build_x_mm == null || p.build_y_mm == null || p.build_z_mm == null) continue;
		const long = Math.max(p.build_x_mm, p.build_y_mm);
		const short = Math.min(p.build_x_mm, p.build_y_mm);
		const ok = s[0] <= long && s[1] <= short && s[2] <= p.build_z_mm;
		(ok ? fits : tooBig).push(p);
	}
	return { fits, tooBig };
}
