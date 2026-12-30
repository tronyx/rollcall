// Reading the first sheet of an Excel file (.xlsx) as rows of text. Such a
// file is a ZIP of XML, which browsers can unpack and read by themselves.

/** The most one part of the file may unpack to, so a broken or hostile
 * one can't fill the memory. */
const MOST = 50_000_000;

const u16 = (d: DataView, at: number) => d.getUint16(at, true);
const u32 = (d: DataView, at: number) => d.getUint32(at, true);

type Part = { method: number; size: number; at: number };

/** The ZIP's parts by name, from the list at its end. */
function parts(d: DataView): Map<string, Part> {
	let end = d.byteLength - 22;
	const first = Math.max(0, end - 0xffff);
	while (end >= first && u32(d, end) !== 0x06054b50) end--;
	if (end < first) throw new Error('not a ZIP file');
	const out = new Map<string, Part>();
	let at = u32(d, end + 16);
	for (let left = u16(d, end + 10); left > 0; left--) {
		if (u32(d, at) !== 0x02014b50) throw new Error('a broken ZIP file');
		const name = u16(d, at + 28);
		out.set(new TextDecoder().decode(new Uint8Array(d.buffer, d.byteOffset + at + 46, name)), {
			method: u16(d, at + 10),
			size: u32(d, at + 20),
			at: u32(d, at + 42)
		});
		at += 46 + name + u16(d, at + 30) + u16(d, at + 32);
	}
	return out;
}

async function unpack(d: DataView, p: Part): Promise<string> {
	const start = p.at + 30 + u16(d, p.at + 26) + u16(d, p.at + 28);
	const packed = new Uint8Array(d.buffer as ArrayBuffer, d.byteOffset + start, p.size);
	if (p.method === 0) return new TextDecoder().decode(packed);
	if (p.method !== 8) throw new Error('a ZIP packed another way');
	const stream = new DecompressionStream('deflate-raw');
	const writer = stream.writable.getWriter();
	// A broken file fails the reading below, which says so.
	writer.write(packed).catch(() => {});
	writer.close().catch(() => {});
	const reader = stream.readable.getReader();
	const decoder = new TextDecoder();
	let text = '';
	let size = 0;
	for (;;) {
		const { done, value } = await reader.read();
		if (done) return text + decoder.decode();
		size += value.byteLength;
		if (size > MOST) {
			await reader.cancel();
			throw new Error('too big');
		}
		text += decoder.decode(value, { stream: true });
	}
}

function xml(text: string): Document {
	const doc = new DOMParser().parseFromString(text, 'application/xml');
	if (doc.getElementsByTagName('parsererror').length) throw new Error('broken XML');
	return doc;
}

const all = (from: Document | Element, name: string) => [...from.getElementsByTagNameNS('*', name)];

/** A string's text, without the reading aids (`rPh`) some languages add. */
const textOf = (e: Element) =>
	all(e, 't')
		.filter((t) => t.parentElement?.localName !== 'rPh')
		.map((t) => t.textContent)
		.join('');

/** A cell's column, counted from 0: `B7` is 1. */
function column(ref: string): number {
	let n = 0;
	for (const c of ref.match(/^[A-Z]+/)?.[0] ?? '') n = n * 26 + c.charCodeAt(0) - 64;
	return n - 1;
}

/** The rows of the file's first sheet, empty ones left out. Throws on a
 * file that isn't one. */
export async function readXlsx(data: ArrayBuffer): Promise<string[][]> {
	const d = new DataView(data);
	const files = parts(d);
	const sheet = [...files.keys()]
		.filter((n) => /^xl\/worksheets\/[^/]+\.xml$/.test(n))
		.sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))[0];
	if (!sheet) throw new Error('no sheet in it');
	const strings = files.get('xl/sharedStrings.xml');
	const shared = strings ? all(xml(await unpack(d, strings)), 'si').map(textOf) : [];
	const rows = all(xml(await unpack(d, files.get(sheet)!)), 'row').map((row) => {
		const cells: string[] = [];
		for (const c of all(row, 'c')) {
			const ref = c.getAttribute('r');
			const at = ref ? column(ref) : cells.length;
			// Excel's last column is XFD.
			if (at < 0 || at > 16383) throw new Error('a broken cell');
			while (cells.length < at) cells.push('');
			const v = all(c, 'v')[0]?.textContent ?? '';
			const type = c.getAttribute('t');
			cells[at] = type === 's' ? (shared[Number(v)] ?? '') : type === 'inlineStr' ? textOf(c) : v;
		}
		return cells;
	});
	return rows.filter((r) => r.some((c) => c.trim() !== ''));
}
