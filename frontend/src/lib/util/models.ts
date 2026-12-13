// Helpers for the model library that don't need a browser.

import type { LibraryModel, ModelFile, SlicedPlate } from '#lib/api/types.ts';

/** The formats the library keeps, and the ones a browser can show in 3D. */
export const MODEL_FORMATS = ['stl', '3mf', 'obj', 'step', 'stp'] as const;
export const PREVIEW_FORMATS = ['stl', '3mf', 'obj'] as const;

/** What the file picker offers. */
export const MODEL_ACCEPT = '.stl,.3mf,.obj,.step,.stp,.zip';

/** Licenses people often pick, for the license field's suggestions. */
export const COMMON_LICENSES = [
	'CC BY',
	'CC BY-SA',
	'CC BY-NC',
	'CC BY-NC-SA',
	'CC BY-ND',
	'CC BY-NC-ND',
	'CC0',
	'MIT',
	'GPL-3.0',
	'Standard Digital File License',
	'Personal use only'
];

/** A file size people can read: 512 B, 1.2 MB, 3.4 GB. */
export function fileSize(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	const units = ['KB', 'MB', 'GB', 'TB'];
	let v = bytes / 1024;
	let i = 0;
	while (v >= 1024 && i < units.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Tags typed as `Desk, cable management, #toys`: lowercase, each once. */
export function parseTags(text: string): string[] {
	const out: string[] = [];
	for (const raw of text.split(',')) {
		const t = raw.trim().replace(/^#+/, '').replace(/\s+/g, ' ').toLowerCase();
		if (t && !out.includes(t)) out.push(t);
	}
	return out;
}

export function formatOf(name: string): string | null {
	const ext = name.split('.').pop()?.toLowerCase() ?? '';
	return (MODEL_FORMATS as readonly string[]).includes(ext) ? ext : null;
}

export function isZip(name: string): boolean {
	return name.toLowerCase().endsWith('.zip');
}

export function canPreview(format: string): boolean {
	return (PREVIEW_FORMATS as readonly string[]).includes(format);
}

/**
 * The file to show in 3D first: an STL (quick and always readable), then an
 * OBJ, then a 3MF; the smallest of the kind, so a big plate doesn't stall
 * the page.
 */
export function previewFile(files: ModelFile[]): ModelFile | null {
	const rank = (f: ModelFile) => ['stl', 'obj', '3mf'].indexOf(f.format);
	const shown = files.filter((f) => canPreview(f.format));
	shown.sort((a, b) => rank(a) - rank(b) || a.size_bytes - b.size_bytes);
	return shown[0] ?? null;
}

/**
 * How to upload files the user picked: each ZIP is a model; the other files
 * are one model together, or one model each.
 */
export function uploadGroups(files: File[], together: boolean): File[][] {
	const zips = files.filter((f) => isZip(f.name)).map((f) => [f]);
	const loose = files.filter((f) => !isZip(f.name));
	if (loose.length === 0) return zips;
	return [...(together ? [loose] : loose.map((f) => [f])), ...zips];
}

/** Files the library won't take, by name. */
export function refused(files: File[]): string[] {
	return files.filter((f) => !formatOf(f.name) && !isZip(f.name)).map((f) => f.name);
}

/** A short line under a model's name: designer, files and size. */
export function modelLine(m: LibraryModel): string {
	const parts: string[] = [];
	if (m.designer) parts.push(`by ${m.designer}`);
	parts.push(`${m.file_count} ${m.file_count === 1 ? 'file' : 'files'}`);
	parts.push(fileSize(m.size_bytes));
	return parts.join(' · ');
}

/** A random model, for when you can't decide what to print. */
export function pickRandom<T>(items: T[], random = Math.random): T | null {
	if (items.length === 0) return null;
	return items[Math.min(items.length - 1, Math.floor(random() * items.length))];
}

/** Slicers that open a file from a link, and how. */
export const SLICERS = [
	{ name: 'Bambu Studio', scheme: 'bambustudio' },
	{ name: 'OrcaSlicer', scheme: 'orcaslicer' }
] as const;

/** The link that opens a file (fetched from `fileUrl`) in a slicer. */
export function slicerLink(scheme: string, fileUrl: string): string {
	return `${scheme}://open?file=${encodeURIComponent(fileUrl)}`;
}

/** `Not sliced · 6 plates · PLA, PETG`, for a 3MF project saved without slicing. */
export function unslicedLine(plates: SlicedPlate[]): string {
	const parts = ['Not sliced'];
	if (plates.length > 1) parts.push(`${plates.length} plates`);
	const types = [
		...new Set(plates.flatMap((p) => p.filaments.map((f) => f.filament_type)).filter(Boolean))
	];
	if (types.length) parts.push(types.join(', '));
	return parts.join(' · ');
}

/** `For Bambu Lab A1 · 0.4 mm nozzle · 0.16 mm layers · Textured PEI Plate`: what a
 * 3MF was set up to print on, or null when it doesn't say. */
export function printSetupLine(
	f: Pick<ModelFile, 'print_printer' | 'print_nozzle_mm' | 'print_layer_mm' | 'print_bed_type'>
): string | null {
	const parts = [
		f.print_printer && `For ${f.print_printer}`,
		f.print_nozzle_mm && `${f.print_nozzle_mm} mm nozzle`,
		f.print_layer_mm && `${f.print_layer_mm} mm layers`,
		f.print_bed_type
	].filter(Boolean);
	return parts.length ? parts.join(' · ') : null;
}

/** Where the picture of a plate of a 3MF is, or null when it has none. */
export function platePicture(fileId: string, p: SlicedPlate): string | null {
	return p.picture ? `/api/model-files/${fileId}/plates/${p.plate}/picture` : null;
}

/** `Plate 2: 13.5 g · 1 h 20 min · PETG, PLA`. */
export function plateLine(p: SlicedPlate, plates: number): string {
	const parts = [`${p.grams} g`];
	if (p.seconds) {
		const m = Math.round(p.seconds / 60);
		parts.push(m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`);
	}
	const types = [...new Set(p.filaments.map((f) => f.filament_type).filter(Boolean))];
	if (types.length) parts.push(types.join(', '));
	return (plates > 1 ? `Plate ${p.plate}: ` : '') + parts.join(' · ');
}
