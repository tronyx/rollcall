import { locationIdFrom, spoolIdFrom } from './nfc.ts';

/**
 * A USB or Bluetooth barcode scanner types like a keyboard, only much
 * faster, and ends with Enter. This tells its keys from a person's: at
 * least `minLength` characters, each within `gapMs` of the one before.
 */
export class WedgeDetector {
	private buffer = '';
	private last = 0;

	constructor(
		private readonly minLength = 6,
		private readonly gapMs = 50
	) {}

	/** Feeds one key; returns the scanned code when a scan ends. */
	feed(key: string, at: number): string | null {
		if (at - this.last > this.gapMs) this.buffer = '';
		this.last = at;
		if (key === 'Enter' || key === 'Tab') {
			const code = this.buffer;
			this.buffer = '';
			return code.length >= this.minLength ? code : null;
		}
		if (key.length === 1) this.buffer = (this.buffer + key).slice(-128);
		else if (key !== 'Shift') this.buffer = '';
		return null;
	}
}

export type Scanned =
	{ kind: 'spool'; id: string } | { kind: 'location'; id: string } | { kind: 'code'; code: string };

/** What a scanned text is: a Rollcall QR label or location tag, else a barcode. */
export function classify(text: string, origin: string, base: string): Scanned {
	const t = text.trim();
	const spool = spoolIdFrom(t, origin, base);
	if (spool) return { kind: 'spool', id: spool };
	const location = locationIdFrom(t, origin, base);
	if (location) return { kind: 'location', id: location };
	return { kind: 'code', code: t };
}
