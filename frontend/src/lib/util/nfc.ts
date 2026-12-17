// NFC tags: Rollcall writes OpenSpool tags (see openspool.ts), which a
// printer's OpenSpool reader understands and which carry the spool's id.
// Scanning also opens older Rollcall tags that hold a spool page's address
// or a bare spool id. Writing and scanning use Web NFC, which Chrome on
// Android has. Every tag also has a serial number of its own, which
// Rollcall links to spools, so a tag that names no spool still finds one.

import { OPENSPOOL_MIME, parseOpenSpool } from './openspool.ts';

/** One record of an NDEF message, as Web NFC reads it. */
export interface NdefRecord {
	recordType: string;
	mediaType?: string;
	encoding?: string;
	data?: DataView;
}

/** A record to write. */
export interface NdefRecordInit {
	recordType: string;
	mediaType?: string;
	data: string | BufferSource;
}

/** Web NFC's reader: what Rollcall uses of it. */
export interface NdefReader {
	write(message: { records: NdefRecordInit[] }, options?: { signal?: AbortSignal }): Promise<void>;
	scan(options?: { signal?: AbortSignal }): Promise<void>;
	addEventListener(
		type: 'reading',
		fn: (e: { serialNumber: string; message: { records: NdefRecord[] } }) => void
	): void;
	addEventListener(type: 'readingerror', fn: () => void): void;
}

type NdefReaderClass = new () => NdefReader;

/** Web NFC's reader, or null where the browser has none. */
export function ndefReader(): NdefReader | null {
	const Reader = (globalThis as { NDEFReader?: NdefReaderClass }).NDEFReader;
	return Reader ? new Reader() : null;
}

export function nfcSupported(): boolean {
	return typeof (globalThis as { NDEFReader?: unknown }).NDEFReader === 'function';
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * The spool a tag's text points at: a spool page address on this Rollcall
 * (`origin` plus `base`, the base path), or a bare spool id.
 */
export function spoolIdFrom(text: string, origin: string, base: string): string | null {
	const t = text.trim();
	if (UUID.test(t)) return t.toLowerCase();
	let url: URL;
	try {
		url = new URL(t);
	} catch {
		return null;
	}
	if (url.origin !== origin) return null;
	const prefix = `${base.replace(/\/+$/, '')}/spools/`;
	if (!url.pathname.startsWith(prefix)) return null;
	const id = url.pathname.slice(prefix.length).replace(/\/+$/, '');
	return UUID.test(id) ? id.toLowerCase() : null;
}

function isJson(r: NdefRecord): boolean {
	return r.recordType === 'mime' && (r.mediaType ?? '').split(';')[0].trim() === OPENSPOOL_MIME;
}

/** The text of a tag's URL, text and JSON records. */
export function recordTexts(records: NdefRecord[]): string[] {
	const out: string[] = [];
	for (const r of records) {
		const known =
			r.recordType === 'url' ||
			r.recordType === 'absolute-url' ||
			r.recordType === 'text' ||
			isJson(r);
		if (!r.data || !known) continue;
		const encoding = r.recordType === 'text' ? (r.encoding ?? 'utf-8') : 'utf-8';
		out.push(new TextDecoder(encoding).decode(r.data));
	}
	return out;
}

/** The spool a tag opens: an OpenSpool tag that Rollcall wrote, or an older Rollcall tag. */
export function spoolIdFromRecords(
	records: NdefRecord[],
	origin: string,
	base: string
): string | null {
	for (const text of recordTexts(records)) {
		const tag = parseOpenSpool(text);
		if (tag) {
			const id = typeof tag.rollcall_id === 'string' ? tag.rollcall_id.trim() : '';
			if (UUID.test(id)) return id.toLowerCase();
			continue;
		}
		const id = spoolIdFrom(text, origin, base);
		if (id) return id;
	}
	return null;
}

/** The address a location's tag holds: the spool list, showing what's there. */
export function locationTagUrl(id: string, origin: string, base: string): string {
	return `${origin}${base.replace(/\/+$/, '')}/?location_id=${id}`;
}

/** The location a tag's text points at: a location tag's address on this Rollcall. */
export function locationIdFrom(text: string, origin: string, base: string): string | null {
	let url: URL;
	try {
		url = new URL(text.trim());
	} catch {
		return null;
	}
	if (url.origin !== origin) return null;
	const path = url.pathname.replace(/\/+$/, '');
	if (path !== base.replace(/\/+$/, '')) return null;
	const id = url.searchParams.get('location_id') ?? '';
	return UUID.test(id) ? id.toLowerCase() : null;
}

/** The location a tag's records point at, if any. */
export function locationIdFromRecords(
	records: NdefRecord[],
	origin: string,
	base: string
): string | null {
	for (const text of recordTexts(records)) {
		const id = locationIdFrom(text, origin, base);
		if (id) return id;
	}
	return null;
}

/** The JSON of an OpenSpool tag that Rollcall didn't write, so it has no spool; else null. */
export function foreignOpenSpool(records: NdefRecord[]): Record<string, unknown> | null {
	for (const t of recordTexts(records)) {
		const tag = parseOpenSpool(t);
		if (tag != null && typeof tag.rollcall_id !== 'string') return tag;
	}
	return null;
}

/**
 * A tag's serial number as Rollcall keeps it: hex digits only, upper case
 * ("04:a2:3b" is "04A23B"), as the server and Spoolman's `card_uids` do.
 * Null if it isn't one.
 */
export function tagSerial(raw: string): string | null {
	const hex = raw.replace(/[:\- ]/g, '').toUpperCase();
	return hex && hex.length <= 64 && /^[0-9A-F]+$/.test(hex) ? hex : null;
}

/** A serial short enough to show: its first and last two bytes, "04:A2…6E:70". */
export function shortSerial(uid: string): string {
	const bytes = uid.match(/.{1,2}/g) ?? [];
	return bytes.length > 4
		? `${bytes.slice(0, 2).join(':')}…${bytes.slice(-2).join(':')}`
		: bytes.join(':');
}

/**
 * Writes `message` to the next tag held to the phone and resolves with the
 * tag's serial number. Web NFC's `write` doesn't say which tag it wrote, so
 * this scans first: the tag is read (with its serial) as it comes near,
 * then written while it's still there; `onread` is called in between, to
 * say to keep holding it. A tag that can't be read is still written, and
 * resolves with null. Rejects as the write does, and with an `AbortError`
 * when `signal` stops it before a tag comes near.
 */
export function writeAndReadSerial(
	reader: Pick<NdefReader, 'scan' | 'write' | 'addEventListener'>,
	message: { records: NdefRecordInit[] },
	signal: AbortSignal,
	onread?: () => void
): Promise<string | null> {
	const stopped = () => new DOMException('Stopped', 'AbortError');
	if (signal.aborted) return Promise.reject(stopped());
	const scanning = new AbortController();
	return new Promise((resolve, reject) => {
		let started = false;
		signal.addEventListener(
			'abort',
			() => {
				scanning.abort();
				// Once writing, the write itself fails with the abort.
				if (started) return;
				started = true;
				reject(stopped());
			},
			{ once: true }
		);
		const write = async (serial: string | null) => {
			if (started) return;
			started = true;
			onread?.();
			try {
				await reader.write(message, { signal });
				resolve(serial);
			} catch (e) {
				reject(e);
			} finally {
				scanning.abort();
			}
		};
		reader.addEventListener('reading', (e) => write(e.serialNumber || null));
		reader.addEventListener('readingerror', () => write(null));
		reader.scan({ signal: scanning.signal }).catch((e) => {
			if (started) return;
			started = true;
			reject(e);
		});
	});
}

/** A plain message for a Web NFC error. */
export function nfcError(e: unknown): string {
	const name = (e as { name?: string })?.name;
	if (name === 'NotAllowedError')
		return 'Rollcall needs permission to use NFC. Allow it for this site and try again.';
	if (name === 'NotSupportedError')
		return "This phone can't use NFC here. Check that NFC is turned on.";
	if (name === 'AbortError') return 'Stopped.';
	if (name === 'NetworkError')
		return "Couldn't reach the tag. Hold it still against the phone and try again.";
	return 'Something went wrong with the tag. Try again.';
}
