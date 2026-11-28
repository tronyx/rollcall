// NFC tags: a tag holds the address of a spool's page, so tapping it with a
// phone opens the spool. Writing and scanning in the browser use Web NFC,
// which Chrome on Android has; other phones open a written tag by themselves.

/** One record of an NDEF message, as Web NFC reads it. */
export interface NdefRecord {
	recordType: string;
	encoding?: string;
	data?: DataView;
}

interface NdefReader {
	write(
		message: { records: { recordType: string; data: string }[] },
		options?: { signal?: AbortSignal }
	): Promise<void>;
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

/** The text of a tag's URL and text records. */
export function recordTexts(records: NdefRecord[]): string[] {
	const out: string[] = [];
	for (const r of records) {
		if (
			!r.data ||
			(r.recordType !== 'url' && r.recordType !== 'absolute-url' && r.recordType !== 'text')
		)
			continue;
		const encoding = r.recordType === 'text' ? (r.encoding ?? 'utf-8') : 'utf-8';
		out.push(new TextDecoder(encoding).decode(r.data));
	}
	return out;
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
