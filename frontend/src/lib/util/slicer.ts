// Tuned settings as an OrcaSlicer or Bambu Studio filament preset, for
// File > Import > Import Configs. The keys and formats follow the slicers'
// own preset files (resources/profiles in each repository).

import type { Filament, Printer, TunedValues } from '../api/types.ts';

export type Slicer = 'orca' | 'bambu';

export const SLICERS: { id: Slicer; name: string }[] = [
	{ id: 'orca', name: 'OrcaSlicer' },
	{ id: 'bambu', name: 'Bambu Studio' }
];

const SAVED = 'rollcall.slicer';

/** The slicer picked last in this browser. */
export function savedSlicer(): Slicer {
	try {
		return localStorage.getItem(SAVED) === 'bambu' ? 'bambu' : 'orca';
	} catch {
		return 'orca';
	}
}

export function rememberSlicer(slicer: Slicer) {
	try {
		localStorage.setItem(SAVED, slicer);
	} catch {
		// Remembering the choice is only a convenience.
	}
}

interface MaterialInfo {
	/** The slicer's filament_type. */
	type: string;
	/** OrcaSlicer's generic preset for it. */
	orca: string;
	/** Bambu Studio's generic preset name, without the "@BBL <printer>" part. */
	bambu: string;
	/**
	 * Bambu Studio's generic presets for it, as "<printer>" or "<printer> <nozzle>":
	 * "X2D 0.4" is "Generic PLA @BBL X2D 0.4 nozzle". No printer is the plain
	 * "Generic PLA".
	 */
	bambuPresets: string[];
	/** The one the X1, P1 and X1E use when they have none of their own. */
	bambuShared: '' | 'X1C';
	density: number;
}

// Which generic presets Bambu Studio has (resources/profiles/BBL, 2.9.2).
const small = (printer: string) => `${printer} 0.2`.trim();
/** Adds the 0.2 mm preset of each printer. */
const withSmall = (presets: string[]) => [
	...presets,
	...[...new Set(presets.map((p) => p.split(' ')[0]))].map(small)
];
// The X2D and H2C have one for 0.4 mm, apart from the one for 0.6 and 0.8 mm.
const EVERYDAY = [
	'',
	'A1',
	'A1M',
	'A2L',
	'H2C',
	'H2C 0.4',
	'H2D',
	'H2DP',
	'H2S',
	'H3C',
	'P1P',
	'P2S',
	'P3C',
	'X2D',
	'X2D 0.4'
];
const EVERYDAY_SMALL = withSmall(EVERYDAY);
// The H2S, H3C and P3C have only one named for 0.4 mm, for 0.6 and 0.8 mm too.
const ENGINEERING = [
	'',
	'A1',
	'H2C',
	'H2C 0.4',
	'H2D',
	'H2DP',
	'H2S 0.4',
	'H3C 0.4',
	'P1P',
	'P2S',
	'P3C 0.4',
	'X2D',
	'X2D 0.4'
];
const ENGINEERING_SMALL = withSmall(ENGINEERING);

// Rollcall's material codes (backend/migrations/0001_initial_schema.sql).
const MATERIALS: Record<string, MaterialInfo> = {
	PLA: {
		type: 'PLA',
		orca: 'Generic PLA @System',
		bambu: 'Generic PLA',
		bambuPresets: EVERYDAY_SMALL,
		bambuShared: '',
		density: 1.24
	},
	'PLA+': {
		type: 'PLA',
		orca: 'Generic PLA @System',
		bambu: 'Generic PLA',
		bambuPresets: EVERYDAY_SMALL,
		bambuShared: '',
		density: 1.23
	},
	'PLA-SILK': {
		type: 'PLA',
		orca: 'Generic PLA Silk @System',
		bambu: 'Generic PLA Silk',
		bambuPresets: EVERYDAY,
		bambuShared: '',
		density: 1.24
	},
	'PLA-MATTE': {
		type: 'PLA',
		orca: 'Generic PLA Matte @System',
		bambu: 'Generic PLA',
		bambuPresets: EVERYDAY_SMALL,
		bambuShared: '',
		density: 1.3
	},
	'PLA-CF': {
		type: 'PLA-CF',
		orca: 'Generic PLA-CF @System',
		bambu: 'Generic PLA-CF',
		bambuPresets: EVERYDAY,
		bambuShared: '',
		density: 1.3
	},
	PETG: {
		type: 'PETG',
		orca: 'Generic PETG @System',
		bambu: 'Generic PETG',
		bambuPresets: EVERYDAY_SMALL,
		bambuShared: '',
		density: 1.27
	},
	'PETG-CF': {
		type: 'PETG-CF',
		orca: 'Generic PETG-CF @System',
		bambu: 'Generic PETG-CF',
		bambuPresets: ['X1C', ...EVERYDAY.slice(1)],
		bambuShared: 'X1C',
		density: 1.3
	},
	ABS: {
		type: 'ABS',
		orca: 'Generic ABS @System',
		bambu: 'Generic ABS',
		bambuPresets: [...ENGINEERING_SMALL, 'X1E', 'X1E 0.2'],
		bambuShared: '',
		density: 1.04
	},
	ASA: {
		type: 'ASA',
		orca: 'Generic ASA @System',
		bambu: 'Generic ASA',
		bambuPresets: [...ENGINEERING_SMALL, 'X1E', 'X1E 0.2'],
		bambuShared: '',
		density: 1.07
	},
	TPU: {
		type: 'TPU',
		orca: 'Generic TPU @System',
		bambu: 'Generic TPU',
		bambuPresets: [...EVERYDAY, 'H3C 0.6', 'H3C 0.8', 'P3C 0.6', 'P3C 0.8'],
		bambuShared: '',
		density: 1.21
	},
	PA: {
		type: 'PA',
		orca: 'Generic PA @System',
		bambu: 'Generic PA',
		bambuPresets: ENGINEERING,
		bambuShared: '',
		density: 1.14
	},
	'PA-CF': {
		type: 'PA-CF',
		orca: 'Generic PA-CF @System',
		bambu: 'Generic PA-CF',
		bambuPresets: [...ENGINEERING, 'X1E'],
		bambuShared: '',
		density: 1.2
	},
	PC: {
		type: 'PC',
		orca: 'Generic PC @System',
		bambu: 'Generic PC',
		bambuPresets: withSmall([
			'',
			...EVERYDAY.slice(1).filter((p) => p !== 'A1M' && p !== 'A2L'),
			'P1S',
			'X1E'
		]),
		bambuShared: '',
		density: 1.2
	},
	HIPS: {
		type: 'HIPS',
		orca: 'Generic HIPS @System',
		bambu: 'Generic HIPS',
		bambuPresets: withSmall([
			'X1C',
			'A1M',
			'A2L',
			...ENGINEERING.filter((p) => p !== '' && p !== 'P1P')
		]),
		bambuShared: 'X1C',
		density: 1.04
	},
	PVA: {
		type: 'PVA',
		orca: 'Generic PVA @System',
		bambu: 'Generic PVA',
		bambuPresets: [
			...ENGINEERING,
			'A1M',
			'A2L',
			...['', 'A1', 'A1M', 'A2L', 'H2C', 'P1P', 'P2S', 'X2D'].map(small)
		],
		bambuShared: '',
		density: 1.23
	}
};

/** The Bambu Studio printer code in "@BBL <code>" for a printer's name or model. */
export function bambuPrinterCode(text: string): string | null {
	const t = text.toLowerCase().replace(/[\s_-]+/g, ' ');
	const rules: [RegExp, string][] = [
		[/\ba1 ?mini\b|\ba1m\b/, 'A1M'],
		[/\ba1\b/, 'A1'],
		[/\ba2l\b/, 'A2L'],
		[/\bh2d ?pro\b|\bh2dp\b/, 'H2DP'],
		[/\bh2d\b/, 'H2D'],
		[/\bh2s\b/, 'H2S'],
		[/\bh2c\b/, 'H2C'],
		[/\bh3c\b/, 'H3C'],
		[/\bp1p\b/, 'P1P'],
		[/\bp1s\b/, 'P1S'],
		[/\bp2s\b/, 'P2S'],
		[/\bp3c\b/, 'P3C'],
		[/\bx1e\b/, 'X1E'],
		[/\bx1 ?c(arbon)?\b|\bx1\b/, 'X1C'],
		[/\bx2d\b/, 'X2D']
	];
	return rules.find(([re]) => re.test(t))?.[1] ?? null;
}

/** "Generic PLA @BBL X2D 0.4 nozzle" for "X2D 0.4", and "Generic PLA @0.2 nozzle" for "0.2". */
function bambuPresetName(m: MaterialInfo, preset: string): string {
	if (!preset) return m.bambu;
	const printer = /^[A-Z]/.test(preset) ? 'BBL ' : '';
	const nozzle = /(^| )\d\.\d$/.test(preset) ? ' nozzle' : '';
	return `${m.bambu} @${printer}${preset}${nozzle}`;
}

/** "Generic PLA" for PLA+: what both slicers call it for a Bambu Lab printer. */
export function genericName(materialCode: string): string | null {
	return MATERIALS[materialCode.toUpperCase()]?.bambu ?? null;
}

export const NOZZLE_SIZES = [0.2, 0.4, 0.6, 0.8];

/** The nozzle size the slicers have presets for that's nearest to this one. */
export function nearestNozzle(size: number): number {
	return NOZZLE_SIZES.reduce((best, n) => (Math.abs(n - size) < Math.abs(best - size) ? n : best));
}

/**
 * The slicer's generic preset to build on, or '' when there's no good match.
 * `nozzleMm` is the size the settings are for. Without one, it's the printer's.
 */
export function suggestBase(
	slicer: Slicer,
	materialCode: string,
	printer: Printer | null,
	nozzleMm: number | null = null
): string {
	const m = MATERIALS[materialCode.toUpperCase()];
	if (!m) return '';
	if (slicer === 'orca') return m.orca;

	const size = nozzleMm ?? printer?.nozzle_diameter_mm ?? 0.4;
	const nozzle = nearestNozzle(size);
	const find = (code: string): string => {
		// The one for this size, then the printer's main one. Neither of the
		// others covers 0.2 mm.
		const names = [`${code} ${nozzle}`.trim()];
		if (nozzle !== 0.2) names.push(code, `${code} 0.4`.trim());
		const preset = names.find((n) => m.bambuPresets.includes(n));
		return preset === undefined ? '' : bambuPresetName(m, preset);
	};

	// For "any printer", the plain presets are the closest thing to a default.
	if (!printer) return m.bambuShared === '' ? find('') : '';
	const code = bambuPrinterCode(`${printer.model ?? ''} ${printer.name}`);
	if (!code) return '';
	if (m.bambuPresets.some((p) => p.split(' ')[0] === code)) return find(code);
	return ['X1C', 'X1E', 'P1S', 'P1P'].includes(code) ? find(m.bambuShared) : '';
}

/** Every generic preset we know of for this slicer and material, for the base picker. */
export function baseOptions(slicer: Slicer, materialCode: string): string[] {
	const m = MATERIALS[materialCode.toUpperCase()];
	if (!m) return [];
	if (slicer === 'orca') return [m.orca];
	return m.bambuPresets.map((p) => bambuPresetName(m, p));
}

/**
 * "Bambu Lab PLA Basic Jade White @X1C (Rollcall)". Settings for one nozzle
 * size say so, as the slicers' own presets do: "@X1C 0.6 nozzle".
 */
export function profileName(
	filament: Filament,
	printer: Printer | null,
	nozzleMm: number | null = null
): string {
	const product = filament.product_name ?? filament.material_code;
	const parts = [filament.brand_name, product, filament.color_name].filter(Boolean).join(' ');
	const nozzle = nozzleMm != null ? ` ${nozzleMm} nozzle` : '';
	return `${parts}${printer ? ` @${printer.name}` : ''}${nozzle} (Rollcall)`;
}

/** A name that's safe as a file name on every system. */
export function profileFileName(name: string): string {
	const safe = name
		.replace(/[\\/:*?"<>|]+/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
	return `${safe || 'filament'}.json`;
}

// The slicers keep some filament values per extruder type ("variant"). OrcaSlicer's
// generic presets list six, and a preset must give a value for each.
const ORCA_VARIANTS = [
	'Direct Drive Standard',
	'Direct Drive High Flow',
	'Direct Drive Extra High Flow',
	'Bowden Standard',
	'Bowden High Flow',
	'Bowden Extra High Flow'
];

const mid = (a: number | null, b: number | null): number | null =>
	a != null && b != null ? Math.round((a + b) / 2) : (a ?? b);

const str = (v: number) => String(Number(v.toFixed(4)));

export interface ProfileInput {
	slicer: Slicer;
	name: string;
	/** The preset it inherits from, or '' for a standalone preset. */
	base: string;
	filament: Filament;
	/** The tuned values; empty ones fall back to the filament's. */
	tuned: TunedValues;
	/** What the brand's own preset in the slicers has. */
	brand?: Settings;
	notes?: string | null;
}

/** What the preset sets, for showing before the download. */
export interface ProfileValue {
	label: string;
	value: string;
	/** Where it came from: you, the brand's own preset in the slicers, or the filament. */
	from: 'tuned' | 'brand' | 'maker';
}

/** Settings by the slicer's name, with one value or one for each type of extruder. */
export type Settings = Record<string, string[]>;

/** Two values of a setting as one text: "60 to 80", or "60" when they're the same. */
export function pair(a: string | undefined, b: string | undefined, between: string): string | null {
	if (a === undefined || b === undefined || a === b) return b ?? a ?? null;
	return `${a}${between}${b}`;
}

/** The preset's values: tuned first, then the brand's own preset, then the filament's maker values. */
export function profileValues(
	filament: Filament,
	tuned: TunedValues,
	brand: Settings = {}
): Record<string, ProfileValue> {
	const out: Record<string, ProfileValue> = {};
	const b = (key: string) => brand[key]?.[0];
	const brands: Record<string, string | null> = {
		nozzle: pair(b('nozzle_temperature'), undefined, ''),
		first_layer: pair(b('nozzle_temperature_initial_layer'), undefined, ''),
		bed: pair(b('textured_plate_temp'), b('hot_plate_temp'), ' and '),
		volumetric: pair(b('filament_max_volumetric_speed'), undefined, ''),
		flow: pair(b('filament_flow_ratio'), undefined, ''),
		fan: pair(b('fan_min_speed'), b('fan_max_speed'), ' to ')
	};
	const put = (key: string, label: string, t: number | null, m: number | null, unit = '') => {
		const from = t != null ? 'tuned' : brands[key] ? 'brand' : 'maker';
		const v = t != null ? str(t) : (brands[key] ?? (m != null ? str(m) : null));
		if (v !== null) out[key] = { label, value: `${v}${unit}`, from };
	};
	const nozzle = mid(filament.nozzle_temp_min_c, filament.nozzle_temp_max_c);
	put('nozzle', 'Nozzle', tuned.nozzle_temp_c, nozzle, '°C');
	put(
		'first_layer',
		'First layer nozzle',
		tuned.first_layer_nozzle_temp_c ?? tuned.nozzle_temp_c,
		nozzle,
		'°C'
	);
	put(
		'bed',
		'Bed (textured and smooth PEI)',
		tuned.bed_temp_c,
		mid(filament.bed_temp_min_c, filament.bed_temp_max_c),
		'°C'
	);
	put('volumetric', 'Max volumetric speed', tuned.max_volumetric_speed_mm3_s, null, ' mm³/s');
	put('flow', 'Flow ratio', tuned.flow_ratio, null);
	put('pa', 'Pressure advance', tuned.pressure_advance, null);
	put('retract_len', 'Retraction length', tuned.retraction_length_mm, null, ' mm');
	put('retract_speed', 'Retraction speed', tuned.retraction_speed_mm_s, null, ' mm/s');
	put('fan', 'Fan', tuned.fan_speed_pct, null, '%');
	return out;
}

/** The slicer's filament type for one of Rollcall's material codes, such as PLA for PLA-SILK. */
export function slicerFilamentType(code: string): string | undefined {
	return MATERIALS[code.toUpperCase()]?.type;
}

/**
 * What a preset sets for a filament, by the slicer's name for it: tuned first,
 * then the brand's own preset, then the maker's.
 */
export function settingValues(f: Filament, t: TunedValues, brand: Settings = {}): Settings {
	const nozzle = mid(f.nozzle_temp_min_c, f.nozzle_temp_max_c);
	const bed = mid(f.bed_temp_min_c, f.bed_temp_max_c);
	const tuned: Record<string, number | null> = {
		nozzle_temperature: t.nozzle_temp_c,
		nozzle_temperature_initial_layer: t.first_layer_nozzle_temp_c ?? t.nozzle_temp_c,
		hot_plate_temp: t.bed_temp_c,
		hot_plate_temp_initial_layer: t.bed_temp_c,
		textured_plate_temp: t.bed_temp_c,
		textured_plate_temp_initial_layer: t.bed_temp_c,
		filament_max_volumetric_speed: t.max_volumetric_speed_mm3_s,
		filament_flow_ratio: t.flow_ratio,
		pressure_advance: t.pressure_advance,
		enable_pressure_advance: t.pressure_advance != null ? 1 : null,
		filament_retraction_length: t.retraction_length_mm,
		filament_retraction_speed: t.retraction_speed_mm_s,
		fan_min_speed: t.fan_speed_pct,
		fan_max_speed: t.fan_speed_pct
	};
	const maker: Record<string, number | null> = {
		nozzle_temperature: nozzle,
		nozzle_temperature_initial_layer: nozzle,
		nozzle_temperature_range_low: f.nozzle_temp_min_c,
		nozzle_temperature_range_high: f.nozzle_temp_max_c,
		hot_plate_temp: bed,
		hot_plate_temp_initial_layer: bed,
		textured_plate_temp: bed,
		textured_plate_temp_initial_layer: bed,
		filament_diameter: f.diameter_mm,
		filament_density: f.density_g_cm3
	};
	const filled = (values: Record<string, number | null>): Settings =>
		Object.fromEntries(
			Object.entries(values).flatMap(([key, v]) => (v == null ? [] : [[key, [str(v)]]]))
		);
	return { ...filled(maker), ...brand, ...filled(tuned) };
}

// What an OrcaSlicer preset that builds on another gives for each extruder type.
const ORCA_PER_VARIANT = [
	'filament_max_volumetric_speed',
	'filament_flow_ratio',
	'filament_retraction_length',
	'filament_retraction_speed'
];

/** The notes as each slicer keeps them. */
export function notesValue(slicer: Slicer, notes: string): string | string[] {
	return slicer === 'orca' ? [notes] : notes;
}

/** The preset as the slicer's JSON. Every value is a list of strings, as in the slicer's own files. */
export function buildProfile(input: ProfileInput): Record<string, unknown> {
	const { slicer, filament: f } = input;
	const m = MATERIALS[f.material_code.toUpperCase()];
	const p: Record<string, unknown> = {
		type: 'filament',
		name: input.name,
		inherits: input.base,
		from: 'User',
		instantiation: 'true',
		version: '1.0.0.0',
		filament_settings_id: [input.name],
		filament_vendor: [f.brand_name]
	};
	if (m) p.filament_type = [m.type];
	if (f.color_hex) p.filament_colour = [f.color_hex.toUpperCase()];
	if (m) p.filament_density = [str(m.density)];

	for (const [key, value] of Object.entries(settingValues(f, input.tuned, input.brand))) {
		const perVariant = slicer === 'orca' && ORCA_PER_VARIANT.includes(key);
		p[key] = perVariant ? ORCA_VARIANTS.map(() => value[0]) : [value[0]];
		if (perVariant) p.filament_extruder_variant = ORCA_VARIANTS;
	}

	const notes = input.notes?.trim();
	if (notes) p.filament_notes = notesValue(slicer, notes);
	return p;
}

/** Saves a preset as a .json download. */
export function downloadProfile(profile: Record<string, unknown>, name: string) {
	const blob = new Blob([JSON.stringify(profile, null, 4) + '\n'], { type: 'application/json' });
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = profileFileName(name);
	document.body.append(a);
	a.click();
	a.remove();
	setTimeout(() => URL.revokeObjectURL(url), 1000);
}
