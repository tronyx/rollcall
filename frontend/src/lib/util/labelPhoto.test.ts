import { describe, expect, it } from 'vitest';
import { dataPart, fitWithin, LONG_EDGE } from './labelPhoto.ts';

describe('label photos', () => {
	it('shrinks the longest side and keeps the shape', () => {
		expect(fitWithin(4032, 3024)).toEqual({ width: LONG_EDGE, height: 1176 });
		expect(fitWithin(3024, 4032)).toEqual({ width: 1176, height: LONG_EDGE });
	});
	it('leaves small photos alone', () => {
		expect(fitWithin(800, 600)).toEqual({ width: 800, height: 600 });
	});
	it('takes the base64 out of a data URL', () => {
		expect(dataPart('data:image/jpeg;base64,/9j/4AAQ')).toBe('/9j/4AAQ');
		expect(dataPart('nonsense')).toBe('');
	});
});
