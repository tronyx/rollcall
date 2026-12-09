import { describe, expect, it } from 'vitest';
import { STORES, mergeStores } from './stores.ts';

describe('store suggestions', () => {
	it('puts your own stores first and lists each name once, in any case', () => {
		expect(mergeStores(['Local Makerspace', ' amazon '], ['Amazon', 'Bambu Lab'])).toEqual([
			'Local Makerspace',
			'amazon',
			'Bambu Lab'
		]);
	});

	it('has no repeats in the built-in list', () => {
		expect(mergeStores(STORES)).toHaveLength(STORES.length);
	});
});
