import { describe, expect, it, vi } from 'vitest';
import {
	foreignOpenSpool,
	locationIdFrom,
	locationTagUrl,
	recordTexts,
	shortSerial,
	spoolIdFrom,
	spoolIdFromRecords,
	tagSerial,
	writeAndReadSerial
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

describe('tag serial numbers', () => {
	it('keeps a serial in one form', () => {
		expect(tagSerial('04:a2:3b:4c')).toBe('04A23B4C');
		expect(tagSerial(' 04-A2 3b ')).toBe('04A23B');
		expect(tagSerial('')).toBeNull();
		expect(tagSerial('not hex')).toBeNull();
	});

	it('shortens a long serial for showing', () => {
		expect(shortSerial('04A23B4C5D6E70')).toBe('04:A2…6E:70');
		expect(shortSerial('04A23B4C')).toBe('04:A2:3B:4C');
	});

	/** A Web NFC reader that a test drives: `tap` brings a tag near. */
	function fakeReader() {
		const on: Record<string, ((e: never) => void)[]> = {};
		const reader = {
			written: [] as unknown[],
			scanning: null as AbortSignal | null,
			addEventListener: (type: string, fn: (e: never) => void) => {
				(on[type] ??= []).push(fn);
			},
			scan: vi.fn(async (o?: { signal?: AbortSignal }) => {
				reader.scanning = o?.signal ?? null;
			}),
			write: vi.fn(async (message: unknown) => {
				reader.written.push(message);
			}),
			tap: (serialNumber: string) =>
				on.reading?.forEach((fn) => fn({ serialNumber, message: { records: [] } } as never)),
			unreadable: () => on.readingerror?.forEach((fn) => fn({} as never))
		};
		return reader;
	}

	it('reads the serial of the tag it writes', async () => {
		const reader = fakeReader();
		const message = { records: [{ recordType: 'url', data: 'https://a.example/' }] };
		const done = writeAndReadSerial(reader, message, new AbortController().signal);
		await Promise.resolve();
		expect(reader.written).toEqual([]);
		reader.tap('04:a2:3b');
		await expect(done).resolves.toBe('04:a2:3b');
		expect(reader.written).toEqual([message]);
		// The scan stops once the tag is written.
		expect(reader.scanning?.aborted).toBe(true);
	});

	it('stops when stopped before a tag comes near', async () => {
		const reader = fakeReader();
		const stop = new AbortController();
		const done = writeAndReadSerial(reader, { records: [] }, stop.signal);
		await Promise.resolve();
		stop.abort();
		await expect(done).rejects.toMatchObject({ name: 'AbortError' });
		expect(reader.scanning?.aborted).toBe(true);
		// A tag held there afterwards isn't written.
		reader.tap('01');
		expect(reader.write).not.toHaveBeenCalled();
	});

	it('stops at once when stopped already', async () => {
		const reader = fakeReader();
		const stop = new AbortController();
		stop.abort();
		await expect(writeAndReadSerial(reader, { records: [] }, stop.signal)).rejects.toMatchObject({
			name: 'AbortError'
		});
		expect(reader.scan).not.toHaveBeenCalled();
	});

	it('says when the tag has been read and is being written', async () => {
		const reader = fakeReader();
		const read = vi.fn();
		let release = () => {};
		reader.write.mockImplementationOnce(() => new Promise<void>((r) => (release = r)));
		const done = writeAndReadSerial(reader, { records: [] }, new AbortController().signal, read);
		await Promise.resolve();
		expect(read).not.toHaveBeenCalled();
		reader.tap('01');
		expect(read).toHaveBeenCalledTimes(1);
		release();
		await expect(done).resolves.toBe('01');
	});

	it('still writes a tag whose serial it cannot read', async () => {
		const reader = fakeReader();
		const done = writeAndReadSerial(reader, { records: [] }, new AbortController().signal);
		await Promise.resolve();
		reader.unreadable();
		await expect(done).resolves.toBeNull();
		expect(reader.write).toHaveBeenCalledTimes(1);
	});

	it('fails when the write fails, and writes once', async () => {
		const reader = fakeReader();
		reader.write.mockRejectedValueOnce(Object.assign(new Error('x'), { name: 'NetworkError' }));
		const done = writeAndReadSerial(reader, { records: [] }, new AbortController().signal);
		await Promise.resolve();
		reader.tap('01');
		reader.tap('01');
		await expect(done).rejects.toMatchObject({ name: 'NetworkError' });
		expect(reader.write).toHaveBeenCalledTimes(1);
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
