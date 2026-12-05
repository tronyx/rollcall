// OpenSpool tags (https://openspool.io/rfid.html): one NDEF record of type
// application/json that tells a printer's reader the filament, so a Bambu
// AMS (through an OpenSpool reader) picks the right type, color and
// temperatures. Rollcall adds the spool's id, which other readers ignore,
// so scanning the tag in Rollcall opens the spool.

import { slicerFilamentType } from './slicer.ts';

export const OPENSPOOL_MIME = 'application/json';

/** The tag's JSON. Every value is a string, as in OpenSpool's own examples. */
export interface OpenSpoolTag {
	protocol: 'openspool';
	version: '1.0';
	type: string;
	color_hex: string;
	brand: string;
	min_temp: string;
	max_temp: string;
	/** Rollcall's spool, for scanning in Rollcall. */
	rollcall_id: string;
}

export interface OpenSpoolInput {
	id: string;
	brand_name: string;
	material_code: string;
	color_hex: string | null;
	nozzle_temp_min_c: number | null;
	nozzle_temp_max_c: number | null;
}

// Nozzle ranges for when the filament has none: Bambu Studio's generic
// presets (nozzle_temperature_range_low/high), which the AMS also uses.
const DEFAULT_TEMPS: Record<string, [number, number]> = {
	PLA: [190, 230],
	'PLA-CF': [210, 240],
	PETG: [220, 260],
	'PETG-CF': [240, 270],
	ABS: [240, 270],
	ASA: [240, 270],
	TPU: [200, 250],
	PA: [260, 290],
	'PA-CF': [260, 290],
	PC: [260, 280],
	HIPS: [220, 270],
	PVA: [220, 250]
};

/** The OpenSpool JSON for a spool. */
export function openSpoolTag(s: OpenSpoolInput): OpenSpoolTag {
	const type = slicerFilamentType(s.material_code) ?? s.material_code.toUpperCase();
	const fallback = DEFAULT_TEMPS[type] ?? DEFAULT_TEMPS.PLA;
	let min = s.nozzle_temp_min_c ?? s.nozzle_temp_max_c ?? fallback[0];
	let max = s.nozzle_temp_max_c ?? s.nozzle_temp_min_c ?? fallback[1];
	if (min > max) [min, max] = [max, min];
	const hex = (s.color_hex ?? '').replace(/^#/, '').toUpperCase();
	return {
		protocol: 'openspool',
		version: '1.0',
		type,
		color_hex: /^[0-9A-F]{6}$/.test(hex) ? hex : 'FFFFFF',
		brand: s.brand_name.trim() || 'Generic',
		min_temp: String(Math.round(min)),
		max_temp: String(Math.round(max)),
		rollcall_id: s.id
	};
}

/** The tag's bytes, as written: compact JSON. */
export function openSpoolBytes(tag: OpenSpoolTag): Uint8Array<ArrayBuffer> {
	return new TextEncoder().encode(JSON.stringify(tag));
}

/** The OpenSpool JSON in a record's text, or null if it isn't one. */
export function parseOpenSpool(text: string): Record<string, unknown> | null {
	let v: unknown;
	try {
		v = JSON.parse(text);
	} catch {
		return null;
	}
	if (!v || typeof v !== 'object' || Array.isArray(v)) return null;
	const o = v as Record<string, unknown>;
	return typeof o.protocol === 'string' && o.protocol.toLowerCase() === 'openspool' ? o : null;
}
