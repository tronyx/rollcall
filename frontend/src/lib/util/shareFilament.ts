// "Share this filament" and "Suggest a correction": links that open the
// Rollcall Filament Database's issue forms on GitHub, filled in from a
// filament. Only catalog values go in the link: never what was paid, notes,
// lot numbers, the shop, or any of Rollcall's own ids.
//
// The query names are the forms' field ids (`.github/ISSUE_TEMPLATE/` in
// tronyx/rollcalldb), and the values are written the way its
// `scripts/lib/form.mjs` reads them.
import type { CatalogEntry, Filament } from '#lib/api/types.ts';

/** What the AI note says when the AI read the filament's values. */
export const AI_NOTE =
	"Rollcall's AI read these values from the label or the product page. Check each one against the label, box or maker's page before you submit.";

/**
 * GitHub fills in an issue form's text boxes from the link but not its
 * drop-down lists, so the note names what to pick in them.
 */
export const PICK_NOTE =
	"GitHub can't fill in the drop-down lists from a link, so pick these yourself:";

const ALNUM = /[\p{Alphabetic}\p{N}]/u;

/**
 * The words of a name with "Plus" as "+" and a "+" joined to the word before
 * it: "PLA Plus" and "PLA +" are both "PLA+". The server's `plus_words`.
 */
const plusWords = (s: string) =>
	s
		.split(/\s+/)
		.filter((w) => w)
		.map((w) => (/^plus$/i.test(w) ? '+' : w))
		.join(' ')
		.replace(/ \+/g, '+')
		.split(' ')
		.filter((w) => w);

/**
 * One name with only letters, digits and "+", lowercase, a character at a
 * time as the server does: PLA and PLA+ are two materials.
 */
const squash = (s: string) =>
	[...plusWords(s).join(' ')]
		.filter((c) => c === '+' || ALNUM.test(c))
		.map((c) => c.toLowerCase())
		.join('');

/**
 * The material as keys see it: a product named "Standard PLA+" or "PLA Plus"
 * is a PLA+ even when its material is PLA. The server's `key_material`.
 */
export function keyMaterial(material: string, product: string | null | undefined): string {
	const m = squash(material);
	if (m === '' || m.endsWith('+')) return material;
	return plusWords(product ?? '').some((w) => squash(w) === `${m}+`) ? `${material}+` : material;
}

/**
 * Brand, material and color with only letters and digits, lowercase: the
 * server's `match_key`, so the same color in two places has the same key.
 */
export function matchKey(brand: string, material: string, color: string): string {
	return [brand, material, color].map(squash).join('|');
}

/**
 * The keys by the name, and by the product line without the material word
 * plus the color ("PolyLite PETG", "Blue" is also "PolyLite Blue"): the
 * server's `ofd_keys`.
 */
export function ofdKeys(brand: string, material: string, product: string, color: string): string[] {
	const key = keyMaterial(material, product);
	const keys = [matchKey(brand, key, color)];
	const drop = new Set([material, key].map((w) => w.toLowerCase()));
	const line = plusWords(product).filter((w) => !drop.has(w.toLowerCase()));
	if (line.length > 0) keys.push(matchKey(brand, key, `${line.join(' ')} ${color}`));
	return keys;
}

/**
 * A SpoolmanDB color's keys. Its product is the material as written, so its
 * "ABS+" (code ABS) stays an ABS+. A "Plus" in front of the color may belong
 * to the material, so such a color has a second key with it there:
 * AzureFilm's ABS "Plus BLACK" is the Black of its ABS Plus, an ABS+. The
 * server's `spoolmandb_keys`.
 */
export function spoolmandbKeys(
	brand: string,
	material: string,
	written: string,
	name: string
): string[] {
	const key = keyMaterial(material, written);
	const keys = [matchKey(brand, key, name)];
	const [first, ...rest] = plusWords(name);
	if (first === '+' && rest.length > 0) {
		keys.push(matchKey(brand, squash(key).endsWith('+') ? key : `${key}+`, rest.join(' ')));
	}
	return keys;
}

/** A catalog entry's keys, as the server makes them for its source. */
function entryKeys(e: CatalogEntry): string[] {
	return e.source === 'spoolmandb'
		? spoolmandbKeys(e.brand_name, e.material_code, e.product_name, e.color_name)
		: ofdKeys(e.brand_name, e.material_code, e.product_name, e.color_name);
}

/**
 * A product line as names compare: without the brand's words and the
 * material word, squashed like a key ("Sunlu PLA Matte" and "PLA Matte" are
 * both "matte").
 */
function productLine(product: string | null | undefined, brand: string, material: string): string {
	const drop = new Set(
		[...brand.split(/\s+/), material, keyMaterial(material, product)].map(squash)
	);
	return plusWords(product ?? '')
		.map(squash)
		.filter((w) => w && !drop.has(w))
		.join('');
}

/**
 * The catalog's entry for this filament, if one of `results` is it. The
 * name key leaves out the product line, so "PLA Matte" and "PLA Silk" in
 * the same color share it. Among those, the same product line wins. A
 * filament without a line takes one without a line, else the first. A
 * filament with a line takes one without a line (a plain SpoolmanDB
 * color), and never another product line: then there's no match.
 */
export function findMatch(f: Filament, results: CatalogEntry[]): CatalogEntry | null {
	const mine = new Set(ofdKeys(f.brand_name, f.material_code, f.product_name ?? '', f.color_name));
	const found = results.filter((e) => entryKeys(e).some((k) => mine.has(k)));
	const line = productLine(f.product_name, f.brand_name, f.material_code);
	// SpoolmanDB names no product line (its product is the material, such as
	// "Flexible (TPU)"), as the server and the Rollcall Filament Database read it.
	const lineOf = (e: CatalogEntry) =>
		e.source === 'spoolmandb' ? '' : productLine(e.product_name, e.brand_name, e.material_code);
	const same = found.find((e) => lineOf(e) === line);
	if (same) return same;
	return found.find((e) => lineOf(e) === '') ?? (line ? null : (found[0] ?? null));
}

/** What to search the catalog for to find this filament. */
export function searchQuery(f: Filament): string {
	return [f.brand_name, f.material_code, f.color_name].join(' ');
}

/**
 * An https:// page without a login, query or fragment (tracking, a
 * variant), else null.
 */
function cleanUrl(raw: string | null | undefined): string | null {
	if (!raw) return null;
	try {
		const u = new URL(raw.trim());
		if (u.protocol !== 'https:') return null;
		return `${u.origin}${u.pathname}`;
	} catch {
		return null;
	}
}

const hexes = (list: readonly string[]) => list.map((h) => h.trim().toUpperCase());
const words = (...parts: (string | null | undefined)[]) =>
	parts
		.map((p) => p?.trim())
		.filter(Boolean)
		.join(' ');

function issueUrl(repo: string, params: [string, string | number | null | undefined][]): string {
	const q = new URLSearchParams();
	for (const [k, v] of params) {
		if (v !== null && v !== undefined && v !== '') q.set(k, String(v));
	}
	return `${repo.replace(/\/+$/, '')}/issues/new?${q}`;
}

/** A range's two ends, or neither: the form refuses one without the other. */
const both = (
	min: number | null | undefined,
	max: number | null | undefined
): [number | null, number | null] => (min != null && max != null ? [min, max] : [null, null]);

/**
 * The "Where the values came from" box: the AI note when the AI read the
 * values, then each drop-down value to pick by hand.
 */
function addNote(f: Filament, multiColor: string | null, abrasive: string | null): string | null {
	const picks = [
		['Multi-color type', multiColor],
		['Finish', f.finish],
		['Abrasive', abrasive]
	].filter(([, v]) => v);
	const parts = [
		f.spec_source === 'llm' ? AI_NOTE : null,
		picks.length > 0 ? [PICK_NOTE, ...picks.map(([k, v]) => `${k}: ${v}`)].join('\n') : null
	].filter((p) => p !== null);
	return parts.length > 0 ? parts.join('\n\n') : null;
}

/** The "Add a filament" form, filled in from the filament. */
export function additionUrl(f: Filament, repo: string): string {
	const nozzle = both(f.nozzle_temp_min_c, f.nozzle_temp_max_c);
	const bed = both(f.bed_temp_min_c, f.bed_temp_max_c);
	const speed = both(f.print_speed_min_mm_s, f.print_speed_max_mm_s);
	const colors = hexes(f.color_hexes);
	const size =
		f.nominal_weight_g != null
			? [f.nominal_weight_g, f.diameter_mm, f.typical_tare_g].filter((v) => v != null).join(', ')
			: null;
	const multiColor = colors.length > 1 ? f.multi_color : null;
	const abrasive = f.is_abrasive == null ? null : f.is_abrasive ? 'Yes' : 'No';
	return issueUrl(repo, [
		['template', 'add-filament.yml'],
		['title', `Add ${words(f.brand_name, f.product_name, f.color_name)}`],
		['brand', f.brand_name],
		['material', f.material_code],
		['product', f.product_name],
		['color', f.color_name],
		['color_hex', colors.length === 1 ? colors[0] : null],
		['color_hexes', colors.length > 1 ? colors.join(' ') : null],
		['multi_color', multiColor],
		['finish', f.finish],
		['density_g_cm3', f.density_g_cm3],
		['td_value', f.td_value],
		['nozzle_temp_min', nozzle[0]],
		['nozzle_temp_max', nozzle[1]],
		['bed_temp_min', bed[0]],
		['bed_temp_max', bed[1]],
		['speed_min', speed[0]],
		['speed_max', speed[1]],
		['drying_temp', f.drying_temp_c],
		['drying_time', f.drying_time_min],
		['abrasive', abrasive],
		['sizes', size],
		['source_url', cleanUrl(f.source_url)],
		['ai_note', addNote(f, multiColor, abrasive)]
	]);
}

/**
 * The `field = value` lines of the "Correct a filament" form: each value
 * the filament has that the catalog's entry has otherwise. Names are never
 * changed here; a rename needs proof the person gives themselves.
 */
export function correctionChanges(f: Filament, e: CatalogEntry): string[] {
	const lines: string[] = [];
	const range = (
		field: string,
		min: number | null | undefined,
		max: number | null | undefined,
		eMin: number | null | undefined,
		eMax: number | null | undefined
	) => {
		if (min != null && max != null && (min !== eMin || max !== eMax)) {
			lines.push(`${field} = [${min}, ${max}]`);
		}
	};
	const one = (field: string, mine: string | number | null | undefined, theirs: unknown) => {
		if (mine != null && mine !== theirs) lines.push(`${field} = ${mine}`);
	};

	range(
		'nozzle_temp_c',
		f.nozzle_temp_min_c,
		f.nozzle_temp_max_c,
		e.nozzle_temp_min_c,
		e.nozzle_temp_max_c
	);
	range('bed_temp_c', f.bed_temp_min_c, f.bed_temp_max_c, e.bed_temp_min_c, e.bed_temp_max_c);
	range(
		'print_speed_mm_s',
		f.print_speed_min_mm_s,
		f.print_speed_max_mm_s,
		e.print_speed_min_mm_s,
		e.print_speed_max_mm_s
	);
	one('drying.temp_c', f.drying_temp_c, e.drying_temp_c);
	one('drying.time_min', f.drying_time_min, e.drying_time_min);
	one('density_g_cm3', f.density_g_cm3, e.density_g_cm3);
	one('td_value', f.td_value, e.td_value);
	one('finish', f.finish, e.finish);

	const mine = hexes(f.color_hexes);
	const theirs = hexes(e.color_hexes.length > 0 ? e.color_hexes : e.color_hex ? [e.color_hex] : []);
	if (mine.length > 0 && mine.join(' ') !== theirs.join(' ')) {
		lines.push(mine.length === 1 ? `color_hex = ${mine[0]}` : `color_hexes = ${mine.join(' ')}`);
	}
	if (mine.length > 1) one('multi_color', f.multi_color, e.multi_color);

	// Only a size of the record upstream_id names: one another source filled
	// in can't be corrected against this id.
	const size = e.sizes.find(
		(s) =>
			(s.from_id == null || s.from_id === e.id) &&
			s.weight_g === f.nominal_weight_g &&
			s.diameter_mm === f.diameter_mm
	);
	if (size)
		one(`sizes[${size.weight_g},${size.diameter_mm}].empty_spool_g`, f.typical_tare_g, size.tare_g);
	return lines;
}

/** The "Correct a filament" form for the catalog's entry, with what differs. */
export function correctionUrl(f: Filament, e: CatalogEntry, repo: string): string {
	return issueUrl(repo, [
		['template', 'correct-filament.yml'],
		['title', `Correct ${words(e.brand_name, e.product_name, e.color_name)}`],
		['upstream_id', e.id],
		['field_changes', correctionChanges(f, e).join('\n')],
		['evidence_url', cleanUrl(f.source_url)]
	]);
}
