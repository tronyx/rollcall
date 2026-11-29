// The label designer: what a label shows, and where. A design is saved as
// JSON on the server (`/api/label-templates`), so `normalizeDesign` accepts
// anything and keeps only what makes sense.

import type { Filament, Spool } from '../api/types.ts';
import { dateOnly, grams } from './format.ts';
import { productLine, tempLine } from './label.ts';

export type QrPlace = 'left' | 'right' | 'none';
export type TextSize = 'xl' | 'lg' | 'md' | 'sm';

export interface LabelLine {
	/** A field id from `LABEL_FIELDS`, `custom:<field id>`, or `text`. */
	field: string;
	size: TextSize;
	bold: boolean;
	/** The words for a `text` line. */
	text?: string;
}

export interface LabelDesign {
	width_mm: number;
	height_mm: number;
	qr: QrPlace;
	/** A color dot in the bottom corner. */
	swatch: boolean;
	lines: LabelLine[];
	/** One field at the bottom, next to the color dot; null for none. */
	footer: string | null;
}

export const MAX_LINES = 8;
export const WIDTH_MM = { min: 15, max: 150 };
export const HEIGHT_MM = { min: 10, max: 100 };

/** What a line can show. */
export const LABEL_FIELDS: { id: string; name: string }[] = [
	{ id: 'color', name: 'Color' },
	{ id: 'brand', name: 'Brand' },
	{ id: 'product', name: 'Material and product' },
	{ id: 'material', name: 'Material' },
	{ id: 'temps', name: 'Print temperatures' },
	{ id: 'nozzle', name: 'Nozzle temperature' },
	{ id: 'bed', name: 'Bed temperature' },
	{ id: 'diameter', name: 'Diameter' },
	{ id: 'weight', name: 'Net weight' },
	{ id: 'remaining', name: 'Remaining weight' },
	{ id: 'code', name: 'Label code' },
	{ id: 'code_or_diameter', name: 'Label code, or else diameter' },
	{ id: 'location', name: 'Location' },
	{ id: 'lot', name: 'Lot number' },
	{ id: 'acquired', name: 'Purchase date' },
	{ id: 'vendor', name: 'Bought from' },
	{ id: 'notes', name: 'Notes' },
	{ id: 'text', name: 'Your own text' }
];

/** Font size of each text size, relative to a 30 mm tall label. */
export const TEXT_MM: Record<TextSize, number> = { xl: 4.4, lg: 3.4, md: 2.6, sm: 2.1 };

/** The built-in look, the same as labels before the designer. */
export const STANDARD_DESIGN: LabelDesign = {
	width_mm: 40,
	height_mm: 30,
	qr: 'left',
	swatch: true,
	lines: [
		{ field: 'color', size: 'lg', bold: true },
		{ field: 'brand', size: 'md', bold: false },
		{ field: 'product', size: 'md', bold: true },
		{ field: 'temps', size: 'md', bold: false }
	],
	footer: 'code_or_diameter'
};

const SIZES: TextSize[] = ['xl', 'lg', 'md', 'sm'];

function clamp(n: unknown, lo: number, hi: number, fallback: number): number {
	const v = typeof n === 'number' ? n : Number(n);
	if (!Number.isFinite(v)) return fallback;
	return Math.round(Math.min(hi, Math.max(lo, v)) * 10) / 10;
}

function validField(f: unknown): f is string {
	return (
		typeof f === 'string' &&
		(LABEL_FIELDS.some((x) => x.id === f) || /^custom:[0-9a-f-]{36}$/i.test(f))
	);
}

/** A design from saved JSON, with anything unknown dropped or set to the standard value. */
export function normalizeDesign(raw: unknown): LabelDesign {
	const d = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
	const lines = (Array.isArray(d.lines) ? d.lines : [])
		.filter((l): l is Record<string, unknown> => !!l && typeof l === 'object')
		.filter((l) => validField(l.field))
		.slice(0, MAX_LINES)
		.map((l) => {
			const line: LabelLine = {
				field: l.field as string,
				size: SIZES.includes(l.size as TextSize) ? (l.size as TextSize) : 'md',
				bold: l.bold === true
			};
			if (line.field === 'text') line.text = typeof l.text === 'string' ? l.text.slice(0, 80) : '';
			return line;
		});
	return {
		width_mm: clamp(d.width_mm, WIDTH_MM.min, WIDTH_MM.max, STANDARD_DESIGN.width_mm),
		height_mm: clamp(d.height_mm, HEIGHT_MM.min, HEIGHT_MM.max, STANDARD_DESIGN.height_mm),
		qr: d.qr === 'right' || d.qr === 'none' ? d.qr : 'left',
		swatch: d.swatch !== false,
		lines,
		footer: validField(d.footer) && d.footer !== 'text' ? d.footer : null
	};
}

/** What a line shows for this spool; empty when the spool has no value. */
export function fieldText(
	line: Pick<LabelLine, 'field' | 'text'>,
	spool: Spool,
	filament: Filament | null
): string {
	const f = line.field;
	if (f.startsWith('custom:')) {
		const c = spool.custom?.find((x) => x.field_id === f.slice(7));
		if (!c || c.value === null) return '';
		const value =
			c.kind === 'boolean'
				? c.value === 'true'
					? 'yes'
					: 'no'
				: c.kind === 'date'
					? dateOnly(c.value)
					: c.value;
		return `${c.name}: ${value}`;
	}
	const temp = (min: number | null | undefined, max: number | null | undefined) =>
		min == null && max == null
			? ''
			: min == null || max == null || min === max
				? `${min ?? max}°C`
				: `${min}–${max}°C`;
	switch (f) {
		case 'color':
			return spool.color_name;
		case 'brand':
			return spool.brand_name;
		case 'product':
			return productLine(spool);
		case 'material':
			return spool.material_code;
		case 'temps':
			return tempLine(filament) ?? '';
		case 'nozzle':
			return temp(filament?.nozzle_temp_min_c, filament?.nozzle_temp_max_c);
		case 'bed': {
			const t = temp(filament?.bed_temp_min_c, filament?.bed_temp_max_c);
			return t && `bed ${t}`;
		}
		case 'diameter':
			return `${spool.diameter_mm} mm`;
		case 'weight':
			return grams(Number(spool.spool_weight_g ?? spool.initial_weight_g));
		case 'remaining':
			return `${grams(Number(spool.remaining_weight_g))} left`;
		case 'code':
			return spool.label_code ? `#${spool.label_code}` : '';
		case 'code_or_diameter':
			return spool.label_code ? `#${spool.label_code}` : `${spool.diameter_mm} mm`;
		case 'location':
			return spool.location_name ?? '';
		case 'lot':
			return spool.lot_number ? `Lot ${spool.lot_number}` : '';
		case 'acquired':
			return dateOnly(spool.purchase_date);
		case 'vendor':
			return spool.vendor ?? '';
		case 'notes':
			return spool.notes ?? '';
		case 'text':
			return line.text ?? '';
		default:
			return '';
	}
}
