import { describe, expect, it } from 'vitest';
import { weightsForBrand } from './spoolWeights.ts';

const known = [
	{ name: 'Devil Design PLA', weight_g: 250 },
	{ name: 'Devil Design PETG', weight_g: 255 },
	{ name: 'ESun PLA+', weight_g: 220 },
	{ name: 'Prusa Prusament PETG', weight_g: 201 },
	{ name: 'Sunlu PLA 1000g blue/grey spool', weight_g: 135 }
];

describe('weightsForBrand', () => {
	it('matches the brand by whole words, ignoring case', () => {
		expect(weightsForBrand(known, 'eSUN').map((k) => k.name)).toEqual(['ESun PLA+']);
		expect(weightsForBrand(known, 'Prusament').map((k) => k.name)).toEqual([
			'Prusa Prusament PETG'
		]);
		expect(weightsForBrand(known, 'Sun')).toEqual([]);
		expect(weightsForBrand(known, '')).toEqual([]);
	});

	it('puts the ones that name the material first', () => {
		expect(weightsForBrand(known, 'Devil Design', 'PLA').map((k) => k.name)).toEqual([
			'Devil Design PLA',
			'Devil Design PETG'
		]);
		expect(weightsForBrand(known, 'devil design', 'PETG')[0].name).toBe('Devil Design PETG');
	});
});
