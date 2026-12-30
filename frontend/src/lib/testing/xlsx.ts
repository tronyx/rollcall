// For tests: an .xlsx file with one sheet, as Pirate Ship writes it. Text
// is in the shared strings, and numbers are cells of their own.
import { deflateRawSync } from 'node:zlib';

const escape = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const NS = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"';

function letters(n: number): string {
	return n < 26
		? String.fromCharCode(65 + n)
		: letters(Math.floor(n / 26) - 1) + String.fromCharCode(65 + (n % 26));
}

function zip(files: [string, string][], packed: boolean): ArrayBuffer {
	const local: Buffer[] = [];
	const list: Buffer[] = [];
	let at = 0;
	for (const [name, text] of files) {
		const raw = Buffer.from(text);
		const data = packed ? deflateRawSync(raw) : raw;
		const head = Buffer.alloc(30);
		head.writeUInt32LE(0x04034b50, 0);
		head.writeUInt16LE(packed ? 8 : 0, 8);
		head.writeUInt32LE(data.length, 18);
		head.writeUInt32LE(raw.length, 22);
		head.writeUInt16LE(name.length, 26);
		const entry = Buffer.alloc(46);
		entry.writeUInt32LE(0x02014b50, 0);
		entry.writeUInt16LE(packed ? 8 : 0, 10);
		entry.writeUInt32LE(data.length, 20);
		entry.writeUInt32LE(raw.length, 24);
		entry.writeUInt16LE(name.length, 28);
		entry.writeUInt32LE(at, 42);
		local.push(head, Buffer.from(name), data);
		list.push(entry, Buffer.from(name));
		at += 30 + name.length + data.length;
	}
	const end = Buffer.alloc(22);
	end.writeUInt32LE(0x06054b50, 0);
	end.writeUInt16LE(files.length, 8);
	end.writeUInt16LE(files.length, 10);
	end.writeUInt32LE(Buffer.concat(list).length, 12);
	end.writeUInt32LE(at, 16);
	return new Uint8Array(Buffer.concat([...local, ...list, end])).buffer;
}

export function xlsx(rows: (string | number)[][], packed = true): ArrayBuffer {
	const shared: string[] = [];
	const cell = (v: string | number, r: number, c: number) => {
		const ref = `${letters(c)}${r + 1}`;
		if (v === '') return `<c r="${ref}"/>`;
		if (typeof v === 'number') return `<c r="${ref}"><v>${v}</v></c>`;
		return `<c r="${ref}" t="s"><v>${shared.push(v) - 1}</v></c>`;
	};
	const body = rows
		.map((row, r) => `<row r="${r + 1}">${row.map((v, c) => cell(v, r, c)).join('')}</row>`)
		.join('');
	return zip(
		[
			['xl/worksheets/sheet1.xml', `<worksheet ${NS}><sheetData>${body}</sheetData></worksheet>`],
			[
				'xl/sharedStrings.xml',
				`<sst ${NS}>${shared.map((s) => `<si><t>${escape(s)}</t></si>`).join('')}</sst>`
			]
		],
		packed
	);
}
