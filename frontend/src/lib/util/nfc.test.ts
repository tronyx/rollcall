import { describe, expect, it } from 'vitest';
import { recordTexts, spoolIdFrom } from './nfc.ts';

const ID = '0192f0a4-7b1c-7d2e-9f00-123456789abc';

describe('NFC tags', () => {
	it('finds the spool in a tag', () => {
		const o = 'https://rollcall.example';
		expect(spoolIdFrom(`${o}/spools/${ID}`, o, '')).toBe(ID);
		expect(spoolIdFrom(`${o}/rollcall/spools/${ID}/`, o, '/rollcall')).toBe(ID);
		expect(spoolIdFrom(` ${ID.toUpperCase()} `, o, '')).toBe(ID);
		expect(spoolIdFrom(`${o}/spools/${ID}`, o, '/rollcall')).toBeNull();
		expect(spoolIdFrom(`https://other.example/spools/${ID}`, o, '')).toBeNull();
		expect(spoolIdFrom(`${o}/spools/not-an-id`, o, '')).toBeNull();
		expect(spoolIdFrom('hello', o, '')).toBeNull();
	});

	it('reads URL and text records', () => {
		const view = (s: string) => new DataView(new TextEncoder().encode(s).buffer);
		expect(
			recordTexts([
				{ recordType: 'url', data: view('https://a.example/') },
				{ recordType: 'text', encoding: 'utf-8', data: view('hi') },
				{ recordType: 'mime', data: view('x') },
				{ recordType: 'empty' }
			])
		).toEqual(['https://a.example/', 'hi']);
	});
});
