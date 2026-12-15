// Spools from another app's export: Spoolman (CSV or JSON), OctoPrint's
// SpoolManager plugin (CSV), or any CSV or JSON file with its columns
// matched by hand. Each comes out as rows in Rollcall's own CSV columns,
// which the server checks and adds as usual.
import { colorFamily } from '#lib/util/spoolList.ts';

/** The columns of Rollcall's spool CSV, in its order. */
export const COLUMNS = [
	'label_code',
	'brand',
	'material',
	'product',
	'color',
	'color_hex',
	'diameter_mm',
	'status',
	'location',
	'spool_count',
	'initial_weight_g',
	'remaining_weight_g',
	'tare_weight_g',
	'refill',
	'purchase_price',
	'currency',
	'purchase_date',
	'vendor',
	'acquisition',
	'discounted',
	'discount_note',
	'lot_number',
	'notes',
	'finish',
	'color_hexes',
	'multi_color'
] as const;
export type Column = (typeof COLUMNS)[number];
export type Row = Partial<Record<Column, string>>;

/** The ones a spool can't do without. */
export const REQUIRED: Column[] = ['brand', 'material', 'color', 'initial_weight_g'];

/** The columns offered for matching by hand, with what to call them. */
export const MAPPABLE: { column: Column; label: string }[] = [
	{ column: 'brand', label: 'Brand' },
	{ column: 'material', label: 'Material' },
	{ column: 'product', label: 'Product' },
	{ column: 'color', label: 'Color name' },
	{ column: 'color_hex', label: 'Color (hex)' },
	{ column: 'diameter_mm', label: 'Diameter (mm)' },
	{ column: 'initial_weight_g', label: 'Filament weight new (g)' },
	{ column: 'remaining_weight_g', label: 'Filament left (g)' },
	{ column: 'tare_weight_g', label: 'Empty spool (g)' },
	{ column: 'purchase_price', label: 'Price' },
	{ column: 'currency', label: 'Currency' },
	{ column: 'purchase_date', label: 'Bought on' },
	{ column: 'vendor', label: 'Bought from' },
	{ column: 'location', label: 'Location' },
	{ column: 'lot_number', label: 'Lot number' },
	{ column: 'status', label: 'Status' },
	{ column: 'label_code', label: 'Label code' },
	{ column: 'notes', label: 'Notes' }
];

export type Format = 'rollcall' | 'spoolman' | 'spoolmanager' | 'other';

export const FORMAT_NAMES: Record<Format, string> = {
	rollcall: "Rollcall's own spreadsheet",
	spoolman: 'A Spoolman export',
	spoolmanager: "An export from OctoPrint's SpoolManager",
	other: 'A file from somewhere else'
};

/** The cells of a CSV file, row by row: quotes, doubled quotes, commas
 * and line breaks inside quotes as usual. */
export function parseCsv(text: string): string[][] {
	const rows: string[][] = [];
	let row: string[] = [];
	let cell = '';
	let quoted = false;
	const s = text.replace(/^\uFEFF/, '');
	for (let i = 0; i < s.length; i++) {
		const c = s[i];
		if (quoted) {
			if (c === '"' && s[i + 1] === '"') {
				cell += '"';
				i++;
			} else if (c === '"') quoted = false;
			else cell += c;
		} else if (c === '"' && cell === '') quoted = true;
		else if (c === ',') {
			row.push(cell);
			cell = '';
		} else if (c === '\n' || c === '\r') {
			if (c === '\r' && s[i + 1] === '\n') i++;
			row.push(cell);
			rows.push(row);
			row = [];
			cell = '';
		} else cell += c;
	}
	if (cell !== '' || row.length) {
		row.push(cell);
		rows.push(row);
	}
	return rows.filter((r) => r.some((c) => c.trim() !== ''));
}

/** A nested object as one level, with dotted keys: `filament.vendor.name`. */
function flatten(o: unknown, prefix = '', out: Record<string, string> = {}) {
	if (o && typeof o === 'object' && !Array.isArray(o)) {
		for (const [k, v] of Object.entries(o)) flatten(v, prefix ? `${prefix}.${k}` : k, out);
	} else if (prefix) {
		out[prefix] = o == null ? '' : Array.isArray(o) ? o.join(',') : String(o);
	}
	return out;
}

/** A CSV or JSON file as its column names and rows. Throws on a file that
 * is neither. */
export function readFile(name: string, text: string) {
	const trimmed = text.replace(/^\uFEFF/, '').trimStart();
	if (/\.json$/i.test(name) || trimmed.startsWith('[') || trimmed.startsWith('{')) {
		let data = JSON.parse(trimmed);
		// One object holding the list, like { "spools": [...] }.
		if (!Array.isArray(data) && data && typeof data === 'object') {
			data = Object.values(data).find(Array.isArray) ?? [data];
		}
		const rows: Record<string, string>[] = (data as unknown[]).map((r) => flatten(r));
		const headers: string[] = [];
		for (const r of rows) for (const k of Object.keys(r)) if (!headers.includes(k)) headers.push(k);
		return { headers, rows };
	}
	const [head = [], ...body] = parseCsv(text);
	const headers = head.map((h) => h.trim());
	const rows = body.map((cells) =>
		Object.fromEntries(headers.map((h, i) => [h, (cells[i] ?? '').trim()]))
	);
	return { headers, rows };
}

/** Which app a file came from, by its columns. */
export function detect(headers: string[]): Format {
	const has = (h: string) => headers.includes(h);
	if (has('filament.material') || has('filament.vendor.name')) return 'spoolman';
	if (has('Spool Name') && has('Total weight [g]')) return 'spoolmanager';
	const lower = headers.map((h) => h.toLowerCase());
	if (REQUIRED.every((c) => lower.includes(c))) return 'rollcall';
	return 'other';
}

// --- Cells ---

/** A cell without the `'` an export puts before text that looks like a formula. */
function unguard(v: string): string {
	return /^'[=+\-@\t\r]/.test(v) ? v.slice(1) : v;
}

/** A number as plain digits: `1000.0` is `1000`; empty when it isn't one. */
function num(v: string | undefined): string {
	if (v == null || v.trim() === '') return '';
	const n = Number(v.replace(/,/g, ''));
	return Number.isFinite(n) ? String(Number(n.toFixed(4))) : '';
}

function hex(v: string | undefined): string {
	const h = (v ?? '').trim().replace(/^#/, '');
	return /^[0-9a-f]{6}([0-9a-f]{2})?$/i.test(h) ? `#${h.slice(0, 6).toUpperCase()}` : '';
}

/** A color name from its hex, for apps that keep only the hex. */
function colorName(h: string): string {
	const f = colorFamily(h || null);
	return f ? f[0].toUpperCase() + f.slice(1) : 'Unknown';
}

const CURRENCY_SIGNS: Record<string, string> = { '€': 'EUR', $: 'USD', '£': 'GBP', '¥': 'JPY' };

function currency(v: string | undefined): string {
	const c = (v ?? '').trim();
	if (CURRENCY_SIGNS[c]) return CURRENCY_SIGNS[c];
	return /^[a-z]{3}$/i.test(c) ? c.toUpperCase() : '';
}

/** `03.02.2025 00:00` (day first) as `2025-02-03`. */
function dayFirstDate(v: string | undefined): string {
	const m = (v ?? '').match(/^(\d{1,2})\.(\d{1,2})\.(\d{4})/);
	return m ? `${m[3]}-${m[2].padStart(2, '0')}-${m[1].padStart(2, '0')}` : '';
}

/** What's left, and so the status, from the weight new and the weight used. */
function weights(initial: string, used: string, archived: boolean): Row {
	const left = initial && used ? Math.max(0, Number(initial) - Number(used)) : null;
	const status = archived
		? 'archived'
		: left === 0
			? 'empty'
			: Number(used) > 0
				? 'active'
				: 'sealed';
	return {
		initial_weight_g: initial,
		remaining_weight_g: left == null ? initial : String(Number(left.toFixed(4))),
		status
	};
}

/** Only the cells with something in them. */
function filled(r: Row): Row {
	return Object.fromEntries(Object.entries(r).filter(([, v]) => v != null && v !== '')) as Row;
}

function fromSpoolman(r: Record<string, string>): Row {
	const c = (k: string) => unguard(r[k] ?? '').trim();
	const h = hex(c('filament.color_hex'));
	const multi = c('filament.multi_color_hexes').split(',').map(hex).filter(Boolean);
	const initial = num(c('initial_weight')) || num(c('filament.weight'));
	return filled({
		brand: c('filament.vendor.name') || 'Generic',
		material: c('filament.material'),
		product: c('filament.name'),
		color: colorName(h || multi[0] || ''),
		color_hex: h,
		color_hexes: multi.length > 1 ? multi.join(';') : '',
		diameter_mm: num(c('filament.diameter')),
		...weights(initial, num(c('used_weight')), /^true$/i.test(c('archived'))),
		tare_weight_g:
			num(c('spool_weight')) ||
			num(c('filament.spool_weight')) ||
			num(c('filament.vendor.empty_spool_weight')),
		purchase_price: num(c('price')) || num(c('filament.price')),
		location: c('location'),
		lot_number: c('lot_nr'),
		notes: c('comment')
	});
}

function fromSpoolManager(r: Record<string, string>): Row {
	// It writes `-` for an empty cell.
	const c = (k: string) => {
		const v = (r[k] ?? '').trim();
		return v === '-' ? '' : v;
	};
	const h = hex(c('Color Code [hex]'));
	const serial = c('Serialnumber');
	return filled({
		brand: c('Vendor') || 'Generic',
		material: c('Material'),
		product: c('Spool Name'),
		color: c('Color Name') || colorName(h),
		color_hex: h,
		diameter_mm: num(c('Diameter [mm]')),
		...weights(num(c('Total weight [g]')), num(c('Used weight [g]')), false),
		tare_weight_g: num(c('Spool weight [g]')),
		purchase_price: num(c('Cost')),
		currency: currency(c('Cost unit')),
		purchase_date: dayFirstDate(c('Purchased on [dd.mm.yyyy]')),
		vendor: c('Purchased from'),
		notes: [c('Note'), serial && `Serial number ${serial}`].filter(Boolean).join(' · ')
	});
}

/** What a column might be called in someone else's file. */
const NAMES: [Column, string[]][] = [
	['color_hex', ['color hex', 'colour hex', 'hex', 'hex code', 'color code', 'colour code', 'rgb']],
	['remaining_weight_g', ['remaining', 'remaining weight', 'left', 'weight left', 'net remaining']],
	['tare_weight_g', ['tare', 'tare weight', 'spool weight', 'empty spool', 'empty spool weight']],
	[
		'initial_weight_g',
		['initial weight', 'net weight', 'weight', 'total weight', 'full weight', 'capacity']
	],
	['purchase_date', ['purchase date', 'purchased on', 'bought', 'bought on', 'date']],
	['vendor', ['purchased from', 'store', 'shop', 'seller', 'retailer', 'bought from']],
	['brand', ['brand', 'manufacturer', 'maker', 'make', 'vendor']],
	['material', ['material', 'type', 'filament type', 'material type']],
	['product', ['product', 'product name', 'name', 'line', 'series']],
	['color', ['color', 'colour', 'color name', 'colour name']],
	['diameter_mm', ['diameter', 'diameter mm']],
	['purchase_price', ['price', 'cost', 'purchase price']],
	['currency', ['currency', 'cost unit']],
	['location', ['location', 'where', 'shelf', 'storage', 'stored']],
	['lot_number', ['lot', 'lot number', 'lot nr', 'batch']],
	['status', ['status', 'state']],
	['label_code', ['label code', 'label']],
	['notes', ['notes', 'note', 'comment', 'comments']]
];

/** A header boiled down: `Net weight (g)` is `net weight`. */
function plain(h: string): string {
	return h
		.toLowerCase()
		.replace(/[([].*?[)\]]/g, ' ')
		.replace(/[^a-z0-9]+/g, ' ')
		.trim();
}

/** A first guess at which of the file's columns is which. */
export function guessMapping(headers: string[]): Partial<Record<Column, string>> {
	const map: Partial<Record<Column, string>> = {};
	const taken = new Set<string>();
	const pick = (match: (p: string, name: string) => boolean) => {
		for (const [column, names] of NAMES) {
			if (map[column]) continue;
			const h = headers.find((h) => !taken.has(h) && names.some((n) => match(plain(h), n)));
			if (h) {
				map[column] = h;
				taken.add(h);
			}
		}
	};
	pick((p, n) => p === n);
	pick((p, n) => ` ${p} `.includes(` ${n} `));
	return map;
}

/** The file's rows in Rollcall's columns. */
export function convert(
	format: Format,
	rows: Record<string, string>[],
	map: Partial<Record<Column, string>> = {}
): Row[] {
	if (format === 'spoolman') return rows.map(fromSpoolman);
	if (format === 'spoolmanager') return rows.map(fromSpoolManager);
	if (format === 'rollcall') {
		return rows.map((r) =>
			filled(
				Object.fromEntries(Object.entries(r).map(([k, v]) => [k.trim().toLowerCase(), v])) as Row
			)
		);
	}
	return rows
		.map((r) =>
			filled(
				Object.fromEntries(
					Object.entries(map)
						.filter(([, h]) => h)
						.map(([column, h]) => [column, unguard((r[h!] ?? '').trim())])
				) as Row
			)
		)
		.filter((r) => Object.keys(r).length)
		.map(withStatus);
}

/** A status from the weights, for a file that has none: some used is
 * active, none left is empty. */
function withStatus(r: Row): Row {
	if (r.status || !r.initial_weight_g || !r.remaining_weight_g) return r;
	const left = Number(num(r.remaining_weight_g));
	const full = Number(num(r.initial_weight_g));
	if (left === 0) return { ...r, status: 'empty' };
	return left < full ? { ...r, status: 'active' } : r;
}

/** The required columns a row lacks. */
export function missing(r: Row): Column[] {
	return REQUIRED.filter((c) => !r[c]);
}

function cell(v: string): string {
	return /[",\n\r]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
}

/** Rows as Rollcall's CSV, with only the columns any row uses. */
export function toCsv(rows: Row[]): string {
	const used = COLUMNS.filter((c) => rows.some((r) => r[c]));
	const lines = [used.join(','), ...rows.map((r) => used.map((c) => cell(r[c] ?? '')).join(','))];
	return lines.join('\n') + '\n';
}
