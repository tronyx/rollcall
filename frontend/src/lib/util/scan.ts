// Adding a spool from a phone: reading the barcode on a box, and the text
// on a label. Browsers with the Barcode Detection API (Chrome on Android)
// use it; others get the same API from a WebAssembly build of ZXing. Label
// text is read with Tesseract when the server can't read photos itself.
// Everything is served by Rollcall, so nothing is fetched from elsewhere.

import { serverUrl } from '#lib/api/client.ts';

/** Retail barcodes, looked up everywhere. */
const RETAIL = ['ean_13', 'ean_8', 'upc_a', 'upc_e'];
/** Makers' own labels (often Code 128), looked up in your saved codes and
 * the catalog's article numbers. */
const FORMATS = [...RETAIL, 'code_128', 'code_39', 'code_93', 'itf'];

export interface DetectedBarcode {
	rawValue: string;
	format: string;
}

export interface Detector {
	detect(source: ImageBitmapSource): Promise<DetectedBarcode[]>;
}

type DetectorClass = {
	new (options: { formats: string[] }): Detector;
	getSupportedFormats(): Promise<string[]>;
};

let detector: Promise<Detector> | null = null;

/** A barcode reader for retail codes, loading the WebAssembly one if needed. */
export function barcodeDetector(): Promise<Detector> {
	detector ??= (async () => {
		const Native = (globalThis as { BarcodeDetector?: DetectorClass }).BarcodeDetector;
		if (Native) {
			const formats = await Native.getSupportedFormats().catch(() => [] as string[]);
			if (formats.includes('ean_13') && formats.includes('code_128')) {
				return new Native({ formats: FORMATS.filter((f) => formats.includes(f)) });
			}
		}
		const [{ BarcodeDetector, prepareZXingModule }, { default: wasm }] = await Promise.all([
			import('barcode-detector/ponyfill'),
			import('zxing-wasm/reader/zxing_reader.wasm?url')
		]);
		prepareZXingModule({
			overrides: {
				locateFile: (path: string, prefix: string) =>
					path.endsWith('.wasm') ? wasm : prefix + path
			}
		});
		return new BarcodeDetector({ formats: FORMATS as never[] });
	})();
	detector.catch(() => (detector = null));
	return detector;
}

/**
 * The code to look up: a UPC-E is written out as the UPC-A it stands for,
 * and other formats are kept as printed when they look like a code.
 */
export function barcodeValue(b: DetectedBarcode): string | null {
	const digits = b.rawValue.replace(/\D/g, '');
	if (b.format === 'upc_e') return expandUpcE(digits);
	if (RETAIL.includes(b.format)) return [8, 12, 13].includes(digits.length) ? digits : null;
	const text = b.rawValue.trim();
	return validCode(text) ? text : null;
}

/** The best code among several read at once: a retail one if there is one. */
export function bestCode(found: DetectedBarcode[]): string | null {
	const sorted = [...found].sort(
		(a, b) => Number(RETAIL.includes(b.format)) - Number(RETAIL.includes(a.format))
	);
	for (const b of sorted) {
		const code = barcodeValue(b);
		if (code) return code;
	}
	return null;
}

/**
 * Whether a typed or read code can be looked up: a UPC or EAN with the
 * right check digit, or up to 64 letters, digits and `-_./`.
 */
export function validCode(code: string): boolean {
	const compact = code.replace(/[\s-]/g, '');
	if (/^(\d{8}|\d{12,14})$/.test(compact)) return validBarcode(compact);
	return /^[A-Za-z0-9][A-Za-z0-9._/-]{0,63}$/.test(code.trim());
}

/** A UPC-E (8 digits, with number system and check digit) as UPC-A. */
export function expandUpcE(code: string): string | null {
	if (!/^[01]\d{7}$/.test(code)) return null;
	const ns = code[0];
	const [m1, m2, m3, m4, m5, m6] = code.slice(1, 7);
	const check = code[7];
	let body: string;
	switch (m6) {
		case '0':
		case '1':
		case '2':
			body = `${m1}${m2}${m6}0000${m3}${m4}${m5}`;
			break;
		case '3':
			body = `${m1}${m2}${m3}00000${m4}${m5}`;
			break;
		case '4':
			body = `${m1}${m2}${m3}${m4}00000${m5}`;
			break;
		default:
			body = `${m1}${m2}${m3}${m4}${m5}0000${m6}`;
	}
	return `${ns}${body}${check}`;
}

/** Whether a typed code is a UPC or EAN with the right check digit. */
export function validBarcode(code: string): boolean {
	const d = code.replace(/[\s-]/g, '');
	if (!/^(\d{8}|\d{12,14})$/.test(d)) return false;
	const digits = [...d].map(Number);
	const check = digits.pop()!;
	const sum = digits.reverse().reduce((s, v, i) => s + (i % 2 === 0 ? v * 3 : v), 0);
	return (10 - (sum % 10)) % 10 === check;
}

/** The first retail barcode in a photo, or null. */
export async function barcodeInImage(file: Blob): Promise<string | null> {
	const [d, bitmap] = await Promise.all([barcodeDetector(), createImageBitmap(file)]);
	try {
		return bestCode(await d.detect(bitmap));
	} finally {
		bitmap.close();
	}
}

/**
 * A photo made small enough to send: at most `max` pixels on its long side,
 * as a JPEG. Phone photos are several megabytes; a label reads fine smaller.
 */
export async function shrinkPhoto(file: Blob, max = 1600): Promise<Blob> {
	const bitmap = await createImageBitmap(file);
	try {
		const scale = Math.min(1, max / Math.max(bitmap.width, bitmap.height));
		const canvas = document.createElement('canvas');
		canvas.width = Math.round(bitmap.width * scale);
		canvas.height = Math.round(bitmap.height * scale);
		canvas.getContext('2d')!.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
		return await new Promise<Blob>((resolve, reject) =>
			canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('encode'))), 'image/jpeg', 0.85)
		);
	} finally {
		bitmap.close();
	}
}

/**
 * A label photo made easy to read: up to 2,400 pixels on its long side, in
 * gray, with the contrast stretched so faint print stands out.
 */
export async function photoForOcr(file: Blob, max = 2400): Promise<Blob> {
	const bitmap = await createImageBitmap(file);
	try {
		const scale = Math.min(1, max / Math.max(bitmap.width, bitmap.height));
		const canvas = document.createElement('canvas');
		canvas.width = Math.round(bitmap.width * scale);
		canvas.height = Math.round(bitmap.height * scale);
		const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
		ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
		const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
		stretchGray(img.data);
		ctx.putImageData(img, 0, 0);
		return await new Promise<Blob>((resolve, reject) =>
			canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('encode'))), 'image/png')
		);
	} finally {
		bitmap.close();
	}
}

/** Turns RGBA pixels gray and stretches them so 1% end up black and 1% white. */
export function stretchGray(px: Uint8ClampedArray) {
	const hist = new Array<number>(256).fill(0);
	for (let i = 0; i < px.length; i += 4) {
		const y = Math.round(0.299 * px[i] + 0.587 * px[i + 1] + 0.114 * px[i + 2]);
		px[i] = y;
		hist[y]++;
	}
	const n = px.length / 4;
	let lo = 0;
	let hi = 255;
	for (let seen = 0; lo < 255 && (seen += hist[lo]) < n * 0.01; lo++);
	for (let seen = 0; hi > 0 && (seen += hist[hi]) < n * 0.01; hi--);
	const range = Math.max(1, hi - lo);
	for (let i = 0; i < px.length; i += 4) {
		const v = Math.max(0, Math.min(255, ((px[i] - lo) * 255) / range));
		px[i] = px[i + 1] = px[i + 2] = v;
	}
}

/**
 * The text on a label photo, read in the browser. The first time, about
 * 7 MB of Tesseract and its English data are downloaded from Rollcall.
 */
export async function readLabelText(
	image: Blob,
	onProgress?: (fraction: number) => void
): Promise<string> {
	const [{ createWorker, OEM }, worker, core] = await Promise.all([
		import('tesseract.js'),
		import('tesseract.js/dist/worker.min.js?url'),
		import('tesseract.js-core/tesseract-core-simd-lstm.wasm.js?url')
	]);
	const abs = (u: string) => new URL(u, location.href).href;
	const w = await createWorker('eng', OEM.LSTM_ONLY, {
		workerPath: abs(worker.default),
		corePath: abs(core.default),
		// Served by Rollcall at a fixed address; see vite.config.ts.
		langPath: abs(serverUrl('/ocr')),
		// Kept by the browser's own cache, not a second copy in its storage.
		cacheMethod: 'none',
		logger: (m: { status: string; progress: number }) => {
			if (m.status === 'recognizing text') onProgress?.(m.progress);
		}
	});
	try {
		const { data: result } = await w.recognize(image);
		return result.text;
	} finally {
		await w.terminate();
	}
}
