import { describe, expect, it } from 'vitest';
import { fitsOn, modelSize, sizeLine } from './modelSize.ts';

const file = (x: number | null, y: number | null, z: number | null) => ({
	size_x_mm: x,
	size_y_mm: y,
	size_z_mm: z
});
const printer = (name: string, x: number | null, y: number | null, z: number | null) => ({
	name,
	build_x_mm: x,
	build_y_mm: y,
	build_z_mm: z
});

describe('model size', () => {
	it('takes the largest of each side over its files', () => {
		expect(modelSize([file(120, 80, 45), file(60, 60, 150), file(null, null, null)])).toEqual([
			120, 80, 150
		]);
		expect(modelSize([file(null, null, null)])).toBeNull();
		expect(modelSize([])).toBeNull();
	});

	it('reads as width × depth × height', () => {
		expect(sizeLine([120, 80, 45.5])).toBe('120 × 80 × 45.5 mm');
	});

	it('says which printers it fits, turned either way on the plate', () => {
		const printers = [
			printer('P1S', 256, 256, 256),
			printer('Tall', 100, 200, 300),
			printer('A1 mini', 180, 180, 180),
			printer('Unknown', null, null, null)
		];
		const fit = fitsOn([190, 90, 150], printers);
		expect(fit.fits.map((p) => p.name)).toEqual(['P1S', 'Tall']);
		expect(fit.tooBig.map((p) => p.name)).toEqual(['A1 mini']);
		// Too tall for all but one.
		expect(fitsOn([50, 50, 280], printers).fits.map((p) => p.name)).toEqual(['Tall']);
		// Exactly the size fits.
		expect(fitsOn([256, 256, 256], printers).fits.map((p) => p.name)).toEqual(['P1S']);
	});
});
