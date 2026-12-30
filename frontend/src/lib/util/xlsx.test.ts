// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { readXlsx } from './xlsx.ts';
import { xlsx } from '#lib/testing/xlsx.ts';

describe('reading an Excel file', () => {
	it('gives its rows as text, whichever way it is packed', async () => {
		const wide = Array.from({ length: 30 }, (_, i) => (i === 29 ? 'last' : ''));
		const rows = [['Name', 'Cost'], ['Ann & <Bo>', 6.26], ['', ''], wide];
		for (const packed of [true, false]) {
			const got = await readXlsx(xlsx(rows, packed));
			expect(got).toHaveLength(3);
			expect(got[0]).toEqual(['Name', 'Cost']);
			expect(got[1]).toEqual(['Ann & <Bo>', '6.26']);
			expect(got[2][29]).toBe('last');
		}
	});

	it('refuses what isn’t one', async () => {
		const text = new Uint8Array(new TextEncoder().encode('Name,Cost\nAnn,6.26\nBo,5')).buffer;
		await expect(readXlsx(text)).rejects.toThrow();
		await expect(readXlsx(new ArrayBuffer(0))).rejects.toThrow();
		// Cut short, or damaged inside.
		const good = xlsx([['Name'], ['Ann']]);
		await expect(readXlsx(good.slice(0, 200))).rejects.toThrow();
		const bad = new Uint8Array(good.slice(0));
		bad.fill(0xff, 60, 90);
		await expect(readXlsx(bad.buffer)).rejects.toThrow();
	});
});
