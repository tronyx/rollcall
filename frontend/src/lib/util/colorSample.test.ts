import { describe, expect, it } from 'vitest';
import { averageHex, centerSquare, withScanned } from './colorSample.ts';

const px = (...rgb: [number, number, number][]) =>
	new Uint8ClampedArray(rgb.flatMap((c) => [...c, 255]));

describe('a color from the camera', () => {
	it('averages pixels as #RRGGBB', () => {
		expect(averageHex(px([255, 0, 0], [255, 0, 0]))).toBe('#FF0000');
		expect(averageHex(px([18, 52, 86]))).toBe('#123456');
		// In light, not in the numbers: half black, half white is a light grey.
		expect(averageHex(px([0, 0, 0], [255, 255, 255]))).toBe('#BCBCBC');
	});

	it('becomes the color, or the first of several, never an extra one', () => {
		expect(withScanned([], '#112233')).toEqual(['#112233']);
		expect(withScanned(['#FF0000'], '#112233')).toEqual(['#112233']);
		expect(withScanned(['#FF0000', '#00FF00'], '#112233')).toEqual(['#112233', '#00FF00']);
	});

	it('is null with no pixels', () => {
		expect(averageHex(new Uint8ClampedArray())).toBeNull();
	});

	it('takes a small square from the middle of the frame', () => {
		expect(centerSquare(1280, 720, 0.05)).toEqual({ x: 622, y: 342, size: 36 });
		expect(centerSquare(4, 4, 0.05)).toEqual({ x: 1, y: 1, size: 2 });
		expect(centerSquare(0, 0, 0.05)).toBeNull();
	});
});
