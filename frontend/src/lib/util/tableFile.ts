// Reading a CSV or JSON file from another app, and guessing which of its
// columns is which: for importing spools and customers.

/** What parts the cells: a comma, or in files from a spreadsheet set to
 * some languages a semicolon or a tab. The heading row's most used one,
 * outside quotes. */
function separator(text: string): string {
	const head = text.replace(/"[^"]*"/g, '').split(/[\r\n]/, 1)[0];
	const count = (c: string) => head.split(c).length;
	return [',', ';', '\t'].reduce((best, c) => (count(c) > count(best) ? c : best));
}

/** The cells of a CSV file, row by row: quotes, doubled quotes, commas
 * and line breaks inside quotes as usual. */
export function parseCsv(text: string): string[][] {
	const rows: string[][] = [];
	let row: string[] = [];
	let cell = '';
	let quoted = false;
	const s = text.replace(/^\uFEFF/, '');
	const sep = separator(s);
	for (let i = 0; i < s.length; i++) {
		const c = s[i];
		if (quoted) {
			if (c === '"' && s[i + 1] === '"') {
				cell += '"';
				i++;
			} else if (c === '"') quoted = false;
			else cell += c;
		} else if (c === '"' && cell === '') quoted = true;
		else if (c === sep) {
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

/** A cell without the `'` an export puts before text that looks like a formula. */
export function unguard(v: string): string {
	return /^'[=+\-@\t\r]/.test(v) ? v.slice(1) : v;
}

/** A header boiled down: `Net weight (g)` is `net weight`. */
function plain(h: string): string {
	return h
		.toLowerCase()
		.replace(/[([].*?[)\]]/g, ' ')
		.replace(/[^a-z0-9]+/g, ' ')
		.trim();
}

/** A first guess at which of the file's columns is which, from what each
 * might be called: the same name first, then one that holds it. */
export function guessColumns<C extends string>(
	headers: string[],
	names: [C, string[]][]
): Partial<Record<C, string>> {
	const map: Partial<Record<C, string>> = {};
	const taken = new Set<string>();
	const pick = (match: (p: string, name: string) => boolean) => {
		for (const [column, known] of names) {
			if (map[column]) continue;
			const h = headers.find((h) => !taken.has(h) && known.some((n) => match(plain(h), n)));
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
