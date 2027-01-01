// A filament as a stand-alone slicer profile for a Bambu Lab printer: every
// setting written out, and no preset it builds on. Bambu Studio offers only
// those for an AMS slot. The settings Rollcall has no value for come from the
// slicer's own generic preset (slicer-data, made by scripts/slicer-presets.py).

import type { Filament, TunedValues } from '../api/types.ts';
import {
	bambuPrinterCode,
	genericName,
	nearestNozzle,
	notesValue,
	pair,
	profileValues,
	settingValues,
	type Settings,
	type Slicer
} from './slicer.ts';

export interface PresetData {
	slicer: Slicer;
	/** The slicer's release, as a preset's version. */
	version: string;
	/** The settings with a value for each type of extruder. */
	perVariant: string[];
	/** Each setting and value in use, once. */
	settings: [key: string, value: string[]][];
	/** A preset's name, the printers it's for, and where its settings are in `settings`. */
	presets: [name: string, printers: string[], settings: number[]][];
}

export interface ResolvedPreset {
	slicer: Slicer;
	name: string;
	/** The printer and nozzle it was found for, such as "Bambu Lab P3C 0.4 nozzle". */
	printer: string;
	version: string;
	perVariant: string[];
	settings: Record<string, string[]>;
}

/** A slicer's presets. They're only downloaded when something asks for them. */
export async function loadPresets(slicer: Slicer): Promise<PresetData> {
	const data =
		slicer === 'orca'
			? await import('../slicer-data/orca.json')
			: await import('../slicer-data/bambu.json');
	return data.default as unknown as PresetData;
}

/** The slicers' name for a Bambu Lab printer, by its name or model: "Bambu Lab A1 mini". */
export function bambuMachine(text: string): string | null {
	const code = bambuPrinterCode(text);
	if (!code) return null;
	const names: Record<string, string> = {
		A1M: 'A1 mini',
		H2DP: 'H2D Pro',
		// Rollcall treats the X1 as an X1 Carbon, but a profile names its printer.
		X1C: /\bx1[\s_-]*c/i.test(text) ? 'X1 Carbon' : 'X1'
	};
	return `Bambu Lab ${names[code] ?? code}`;
}

/** The printers a slicer has presets for, by its own names. */
export function machines(data: PresetData): string[] {
	const names = data.presets.flatMap(([, printers]) =>
		printers.map((p) => p.replace(/ [\d.]+ nozzle$/, ''))
	);
	return [...new Set(names)].sort();
}

/** The slicer's generic preset for a material on a printer with this nozzle, if it has one. */
export function findPreset(
	data: PresetData,
	materialCode: string,
	machine: string,
	nozzleMm: number
): ResolvedPreset | null {
	const generic = genericName(materialCode);
	const printer = `${machine} ${nearestNozzle(nozzleMm)} nozzle`;
	const found = data.presets.find(
		([name, printers]) => name.split(' @')[0] === generic && printers.includes(printer)
	);
	if (!found) return null;
	return {
		slicer: data.slicer,
		name: found[0],
		printer,
		version: data.version,
		perVariant: data.perVariant,
		settings: Object.fromEntries(found[2].map((i) => data.settings[i]))
	};
}

/**
 * The name to give a stand-alone profile. The slicers show the part before the
 * @, and Bambu Studio leaves one without an @ out of the AMS list, so a name
 * without one gets the printer.
 */
export function standaloneName(name: string, printer: string): string {
	const text = name.trim().replace(/^[@\s]+/, '');
	return text.includes('@') ? text : `${text} @${printer}`;
}

/** The same id for the same filament, in the form the slicers give their own: P and 7 digits. */
function filamentId(name: string): string {
	// FNV-1a. It only has to differ between the names in someone's slicer.
	let hash = 0x811c9dc5;
	for (const byte of new TextEncoder().encode(name.split('@')[0].trim())) {
		hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
	}
	return `P${hash.toString(16).padStart(8, '0').slice(1)}`;
}

export interface StandaloneInput {
	preset: ResolvedPreset;
	name: string;
	filament: Filament;
	/** The tuned values; empty ones fall back to the filament's, then the preset's. */
	tuned: TunedValues;
	/** What the brand's own preset in the slicers has, for this preset's types of extruder. */
	brand?: Settings;
	notes?: string | null;
}

/** The profile as the slicer's JSON. */
export function standaloneProfile(input: StandaloneInput): Record<string, string | string[]> {
	const { preset, name, filament } = input;
	const variants = preset.settings.filament_extruder_variant;
	const p: Record<string, string | string[]> = { ...preset.settings };
	for (const [key, value] of Object.entries(settingValues(filament, input.tuned, input.brand))) {
		p[key] = preset.perVariant.includes(key)
			? variants.map((_, i) => value[i] ?? value[0])
			: [value[0]];
	}
	if (filament.color_hex) p.filament_colour = [filament.color_hex.toUpperCase()];
	const notes = input.notes?.trim();
	if (notes) p.filament_notes = notesValue(preset.slicer, notes);
	return {
		...p,
		name,
		inherits: '',
		from: 'User',
		version: preset.version,
		filament_id: filamentId(name),
		filament_settings_id: [name],
		filament_vendor: [filament.brand_name],
		compatible_printers: [preset.printer]
	};
}

/** A profile for every color of a product: "eSUN PLA+ @Bambu Lab P3C 0.4 nozzle". */
export function productProfileName(filament: Filament, printer: string, nozzleMm: number): string {
	const product = filament.product_name ?? filament.material_code;
	return `${filament.brand_name} ${product} @${printer} ${nozzleMm} nozzle`;
}

export interface ResolvedValue {
	label: string;
	value: string;
	from: 'tuned' | 'brand' | 'filament' | 'slicer';
}

/**
 * The profile's main values and where each is from: your tuned settings, then
 * the brand's own preset in the slicers, then the filament's own, then the
 * slicer's generic preset. Without that one to read, only the others.
 */
export function resolveValues(
	filament: Filament,
	tuned: TunedValues,
	preset: ResolvedPreset | null,
	brand: Settings = {}
): ResolvedValue[] {
	const own = profileValues(filament, tuned, brand);
	// "nil" leaves a setting to the printer.
	const first = (key: string) => {
		const value = preset?.settings[key]?.[0];
		return value === undefined || value === 'nil' ? null : value;
	};
	const rows: [key: string, label: string, value: string | null, unit: string][] = [
		['nozzle', 'Nozzle', first('nozzle_temperature'), '°C'],
		['first_layer', 'First layer nozzle', first('nozzle_temperature_initial_layer'), '°C'],
		['bed', 'Bed (textured and smooth PEI)', first('textured_plate_temp'), '°C'],
		['volumetric', 'Max volumetric speed', first('filament_max_volumetric_speed'), ' mm³/s'],
		['flow', 'Flow ratio', first('filament_flow_ratio'), ''],
		['pa', 'Pressure advance', null, ''],
		['retract_len', 'Retraction length', first('filament_retraction_length'), ' mm'],
		['retract_speed', 'Retraction speed', first('filament_retraction_speed'), ' mm/s'],
		[
			'fan',
			'Fan',
			pair(first('fan_min_speed') ?? undefined, first('fan_max_speed') ?? undefined, ' to '),
			'%'
		]
	];
	return rows.flatMap(([key, label, value, unit]): ResolvedValue[] => {
		const mine = own[key];
		if (mine)
			return [{ label, value: mine.value, from: mine.from === 'maker' ? 'filament' : mine.from }];
		return value === null ? [] : [{ label, value: `${value}${unit}`, from: 'slicer' }];
	});
}
