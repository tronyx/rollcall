import { describe, expect, it } from 'vitest';
import { isChunkLoadError } from './chunkError.ts';

describe('isChunkLoadError', () => {
	it("knows each browser's words for a part that couldn't load", () => {
		for (const message of [
			'Failed to fetch dynamically imported module: http://x/_app/immutable/nodes/3.abc.js',
			'error loading dynamically imported module: http://x/_app/immutable/chunks/a.js',
			'Importing a module script failed.',
			'Unable to preload CSS for /_app/immutable/assets/a.css'
		]) {
			expect(isChunkLoadError(new TypeError(message))).toBe(true);
			expect(isChunkLoadError(message)).toBe(true);
		}
	});

	it('leaves other errors alone', () => {
		expect(isChunkLoadError(new Error('Network request failed'))).toBe(false);
		expect(isChunkLoadError(undefined)).toBe(false);
		expect(isChunkLoadError({ message: 42 })).toBe(false);
	});
});
