/**
 * 1234.5 → "1,235 g"; 12.3 → "12.3 g"; 12.34 → "12.34 g" (decimals, up to
 * the two slicers show, only below 100 g).
 */
export function grams(g: number): string {
	const digits = Math.abs(g) < 100 ? 2 : 0;
	return `${g.toLocaleString('en-US', { maximumFractionDigits: digits })} g`;
}

/** A spool entry's net weight: "1,000 g", or "2 × 1,000 g" for several spools. */
export function netWeight(s: {
	spool_count: number;
	spool_weight_g: number;
	initial_weight_g: number;
}): string {
	return s.spool_count > 1
		? `${s.spool_count} × ${grams(s.spool_weight_g)}`
		: grams(s.initial_weight_g);
}

/** "1 of 3 spools left" once some are used up; null while all are left. */
export function spoolsLeft(s: { spool_count: number; spools_left: number }): string | null {
	return s.spools_left < s.spool_count && s.spool_count > 1
		? `${s.spools_left} of ${s.spool_count} spools left`
		: null;
}

/**
 * A merge or a change in the number of spools: undoing only its weight
 * would leave the spool count wrong, so it has no Undo.
 */
export function changesSpoolCount(ev: { kind: string; note: string | null }): boolean {
	return ev.kind === 'correction' && /^(Merged in \d+ spool|Spools: \d+ → \d+)/.test(ev.note ?? '');
}

export function kg(value: number): string {
	return `${value.toLocaleString('en-US', { maximumFractionDigits: 2 })} kg`;
}

export function range(min: number | null, max: number | null, unit: string): string | null {
	if (min == null && max == null) return null;
	if (min == null || max == null || min === max) return `${min ?? max}${unit}`;
	return `${min}–${max}${unit}`;
}

/** Text color that stays readable on top of a swatch. */
export function contrastText(hex: string | null): 'black' | 'white' {
	if (!hex || !/^#[0-9a-f]{6}$/i.test(hex)) return 'black';
	const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
	const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
	return lum > 0.55 ? 'black' : 'white';
}

/**
 * Bar color for remaining filament. The colors are set in app.css, a step
 * darker on light pages so the fill stands out from the bar's track.
 */
export function levelColor(pct: number, lowStock: boolean): string {
	if (lowStock || pct < 20) return 'bg-(--level-red)';
	if (pct < 40) return 'bg-(--level-orange)';
	if (pct < 60) return 'bg-(--level-yellow)';
	return 'bg-(--level-green)';
}

/** "2026-11-27T17:55:00Z" → "Nov 27, 2026, 12:55 PM" in the viewer's time zone. */
export function dateTime(iso: string | null): string {
	if (!iso) return '';
	return new Date(iso).toLocaleString('en-US', { dateStyle: 'medium', timeStyle: 'short' });
}

/**
 * When a print happened: when it finished, or for one still waiting to be
 * printed (or logged before finish times were kept), when it was added.
 */
export function printedAt(p: { created_at: string; finished_at?: string | null }): string {
	return p.finished_at ?? p.created_at;
}

/** A size in bytes as megabytes or gigabytes: "12.4 MB", "1.5 GB". */
export function storageSize(bytes: number): string {
	const mb = bytes / 1024 / 1024;
	if (mb >= 1024) return `${(mb / 1024).toFixed(1)} GB`;
	return `${mb >= 100 ? Math.round(mb) : mb.toFixed(1)} MB`;
}

/** A timestamp's local date: "Nov 27, 2026". */
export function dayOf(iso: string | null): string {
	if (!iso) return '';
	return new Date(iso).toLocaleDateString('en-US', { dateStyle: 'medium' });
}

/** "2026-11-27" (a date with no time) → "Nov 27, 2026", without a time-zone shift. */
export function dateOnly(ymd: string | null): string {
	if (!ymd) return '';
	const [y, m, d] = ymd.split('-').map(Number);
	return new Date(y, m - 1, d).toLocaleDateString('en-US', { dateStyle: 'medium' });
}

const eventLabels: Record<string, string> = {
	initial: 'Added',
	print: 'Print',
	quick_adjust: 'Quick adjust',
	weigh_in: 'Weigh-in',
	correction: 'Correction'
};

export function eventLabel(kind: string): string {
	return eventLabels[kind] ?? kind;
}

/** −12.5 → "−12.5 g", 40 → "+40 g", 0 → "0 g". */
export function signedGrams(g: number): string {
	if (g === 0) return grams(0);
	return `${g > 0 ? '+' : '−'}${grams(Math.abs(g))}`;
}

/** An ISO timestamp → the value a `datetime-local` input expects, in local time. */
export function toLocalInput(iso: string | null): string {
	if (!iso) return '';
	const d = new Date(iso);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A `datetime-local` value (local time) → ISO timestamp, or null when empty. */
export function fromLocalInput(value: string): string | null {
	return value ? new Date(value).toISOString() : null;
}

/** "Bought Nov 27, 2026 from Micro Center", "Gift from Sam", or null if nothing is known. */
export function acquiredLine(x: {
	acquisition: 'bought' | 'gift' | 'other';
	purchase_date: string | null;
	vendor: string | null;
}): string | null {
	if (!x.purchase_date && !x.vendor && x.acquisition === 'bought') return null;
	const verb = { bought: 'Bought', gift: 'Gift', other: 'Acquired' }[x.acquisition];
	return [verb, x.purchase_date && dateOnly(x.purchase_date), x.vendor && `from ${x.vendor}`]
		.filter(Boolean)
		.join(' ');
}

/** The site a product link points at, as a store name: "amazon.com". */
export function storeName(url: string | null | undefined): string {
	if (!url) return '';
	try {
		return new URL(url).hostname.replace(/^www\./, '');
	} catch {
		return '';
	}
}

export type HumidityLevel = 'dry' | 'ok' | 'humid';

/** Rough bands for filament storage: under 20% is dry, over 40% needs drying soon. */
export function humidityLevel(pct: number): HumidityLevel {
	return pct < 20 ? 'dry' : pct <= 40 ? 'ok' : 'humid';
}

/** "$12.40" in the person's locale; a bad currency code falls back to "12.40 XYZ". */
export function money(amount: number, currency: string): string {
	try {
		return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(amount);
	} catch {
		return `${amount.toFixed(2)} ${currency}`;
	}
}

/** What the filament left is worth, from the purchase price; null without one. */
export function valueLeft(s: {
	purchase_price: number | null;
	initial_weight_g: number;
	remaining_weight_g: number;
}): number | null {
	if (s.purchase_price == null || s.initial_weight_g <= 0) return null;
	return (s.purchase_price * Math.max(0, s.remaining_weight_g)) / s.initial_weight_g;
}

/** "214 m", or "1.2 km" past a thousand metres. */
export function metres(m: number): string {
	return m >= 1000 ? `${(m / 1000).toFixed(1)} km` : `${Math.round(m)} m`;
}

/** Amounts in several currencies, "$12.50 + €3.00"; "" for none. `first` comes first. */
export function costs(c: Record<string, number>, first?: string): string {
	return Object.entries(c)
		.filter(([, v]) => v !== 0)
		.sort(([a], [b]) => Number(b === first) - Number(a === first))
		.map(([cur, v]) => money(v, cur))
		.join(' + ');
}

/** How long a print ran: "45 min", "2 h 5 min", "1 d 3 h". */
export function duration(seconds: number): string {
	if (seconds < 60) return `${Math.round(seconds)} s`;
	const m = Math.round(seconds / 60);
	if (m < 60) return `${m} min`;
	const h = Math.floor(m / 60);
	if (h < 24) return m % 60 ? `${h} h ${m % 60} min` : `${h} h`;
	const d = Math.floor(h / 24);
	return h % 24 ? `${d} d ${h % 24} h` : `${d} d`;
}

/** Energy: "1.94 kWh" (up to 2 decimals under 10), "12.3 kWh" from 10 up. */
export function kwh(v: number): string {
	const digits = Math.abs(v) < 10 ? 2 : 1;
	return `${v.toLocaleString('en-US', { maximumFractionDigits: digits })} kWh`;
}

/** Today as "2026-12-10", in this browser's time zone. */
export function localToday(now = new Date()): string {
	const p = (n: number) => String(n).padStart(2, '0');
	return `${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}`;
}
