import { describe, expect, it } from 'vitest';
import { FAILURE_REASONS, failureLabel, successRate } from './failure.ts';

describe('failure reasons', () => {
	it('names every reason the server knows, once', () => {
		const ids = FAILURE_REASONS.map((r) => r.id);
		expect(new Set(ids).size).toBe(ids.length);
		expect(ids).toEqual([
			'adhesion',
			'spaghetti',
			'clog',
			'layer_shift',
			'warping',
			'filament',
			'power',
			'other'
		]);
	});

	it('labels a reason, and a missing one', () => {
		expect(failureLabel('adhesion')).toBe('Came off the bed');
		expect(failureLabel(null)).toBe('No reason given');
		expect(failureLabel(undefined)).toBe('No reason given');
	});

	it('works out a success rate, whole percent', () => {
		expect(successRate(10, 1)).toBe(90);
		expect(successRate(3, 1)).toBe(67);
		expect(successRate(0, 0)).toBeNull();
	});
});
