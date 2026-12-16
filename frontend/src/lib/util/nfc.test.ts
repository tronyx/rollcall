import { describe, expect, it } from 'vitest';
import {
	foreignOpenSpool,
	locationIdFrom,
	locationTagUrl,
	recordTexts,
	spoolIdFrom,
	spoolIdFromRecords
} from './nfc.ts';
import { openSpoolBytes, openSpoolTag } from './openspool.ts';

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
				{ recordType: 'mime', mediaType: 'application/json', data: view('{}') },
				{ recordType: 'empty' }
			])
		).toEqual(['https://a.example/', 'hi', '{}']);
	});

	it('opens the spool of an OpenSpool tag Rollcall wrote, and of an older tag', () => {
		const o = 'https://rollcall.example';
		const bytes = openSpoolBytes(
			openSpoolTag({
				id: ID,
				brand_name: 'Polymaker',
				material_code: 'PLA',
				color_hex: '#112233',
				nozzle_temp_min_c: 200,
				nozzle_temp_max_c: 220,
				bed_temp_min_c: null,
				bed_temp_max_c: null,
				finish: null
			})
		);
		const json = {
			recordType: 'mime',
			mediaType: 'application/json',
			data: new DataView(bytes.buffer)
		};
		expect(spoolIdFromRecords([json], o, '')).toBe(ID);
		expect(foreignOpenSpool([json])).toBeNull();

		const url = {
			recordType: 'url',
			data: new DataView(new TextEncoder().encode(`${o}/spools/${ID}`).buffer)
		};
		expect(spoolIdFromRecords([url], o, '')).toBe(ID);

		const other = new TextEncoder().encode(
			JSON.stringify({ protocol: 'openspool', version: '1.0', type: 'PLA', color_hex: 'FFAABB' })
		);
		const foreign = {
			recordType: 'mime',
			mediaType: 'application/json',
			data: new DataView(other.buffer)
		};
		expect(spoolIdFromRecords([foreign], o, '')).toBeNull();
		expect(foreignOpenSpool([foreign])).toMatchObject({ type: 'PLA', color_hex: 'FFAABB' });
	});
});

describe('location tags', () => {
	it('round-trips a location', () => {
		const o = 'https://rollcall.example';
		expect(locationTagUrl(ID, o, '')).toBe(`${o}/?location_id=${ID}`);
		expect(locationIdFrom(locationTagUrl(ID, o, ''), o, '')).toBe(ID);
		expect(locationIdFrom(locationTagUrl(ID, o, '/rollcall/'), o, '/rollcall')).toBe(ID);
		expect(locationIdFrom(`${o}/?location_id=nope`, o, '')).toBeNull();
		expect(locationIdFrom(`https://other.example/?location_id=${ID}`, o, '')).toBeNull();
		expect(locationIdFrom(`${o}/spools/${ID}`, o, '')).toBeNull();
		// A spool tag isn't a location.
		expect(spoolIdFrom(locationTagUrl(ID, o, ''), o, '')).toBeNull();
	});
});
