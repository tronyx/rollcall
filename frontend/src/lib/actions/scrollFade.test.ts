import { describe, expect, it } from 'vitest';
import { fadeWidths } from './scrollFade.ts';

describe('fadeWidths', () => {
	it('fades nothing when the row fits', () => {
		expect(fadeWidths(0, 300, 300)).toEqual({ start: 0, end: 0 });
		expect(fadeWidths(0, 300, 300.5)).toEqual({ start: 0, end: 0 });
	});

	it('fades the end there is more past', () => {
		expect(fadeWidths(0, 300, 500)).toEqual({ start: 0, end: 28 });
		expect(fadeWidths(100, 300, 500)).toEqual({ start: 28, end: 28 });
		expect(fadeWidths(200, 300, 500)).toEqual({ start: 28, end: 0 });
	});
});
