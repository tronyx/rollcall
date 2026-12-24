// Suggestions and summaries for the equipment page.

import type { Equipment, EquipmentCategory, EquipmentFilter } from '../api/types.ts';

/** Kinds offered while typing; anything else can be typed too. */
export const KIND_SUGGESTIONS: Record<EquipmentCategory, string[]> = {
	equipment: ['Nozzle', 'Hotend', 'AMS', 'Dry box', 'Enclosure', 'Camera', 'Upgrade'],
	accessory: ['Build plate', 'Tool', 'Spare part', 'Lubricant', 'Glue', 'Cleaning', 'Storage']
};

/** "Bambu Lab · H2D-NZ-04" or null. */
export function makerLine(e: Pick<Equipment, 'brand_name' | 'model'>): string | null {
	return [e.brand_name, e.model].filter(Boolean).join(' · ') || null;
}

/** Brands and printers that the given items use, for filters that only offer useful choices. */
export function usedIds(items: Pick<Equipment, 'brand_id' | 'printer_id'>[]) {
	return {
		brands: new Set(items.map((i) => i.brand_id).filter((x): x is string => !!x)),
		printers: new Set(items.map((i) => i.printer_id).filter((x): x is string => !!x))
	};
}

/** The same filters as `GET /api/equipment`, applied to a loaded list. */
export function filterEquipment(items: Equipment[], f: EquipmentFilter): Equipment[] {
	const needle = f.q?.trim().toLowerCase();
	return items.filter(
		(e) =>
			(!f.category || e.category === f.category) &&
			(!f.brand_id || e.brand_id === f.brand_id) &&
			(!f.printer || (f.printer === 'none' ? !e.printer_id : e.printer_id === f.printer)) &&
			(f.include_retired || !e.retired) &&
			(!f.low || e.running_low) &&
			(!needle ||
				[e.name, e.kind, e.model, e.brand_name, e.notes].some((v) =>
					v?.toLowerCase().includes(needle)
				))
	);
}

/**
 * How many items are running low among those the filters would show: the
 * tab, brand, printer, search and retired ones, whether only the low ones
 * are shown or not.
 */
export function lowCount(items: Equipment[], f: EquipmentFilter = {}): number {
	return filterEquipment(items, { ...f, low: true }).length;
}

/** An item with a minimum: "2 left, keep 3"; null without one. */
export function lowLine(e: Pick<Equipment, 'quantity' | 'keep_at_least'>): string | null {
	return e.keep_at_least == null ? null : `${e.quantity} left, keep ${e.keep_at_least}`;
}

/** The address's query with the low-only filter on (`low=1`) or off, the rest kept. */
export function withLow(search: string, low: boolean): string {
	const p = new URLSearchParams(search);
	if (low) p.set('low', '1');
	else p.delete('low');
	const s = p.toString();
	return s ? `?${s}` : '';
}

/** The filters an address can set (`?category=`, `brand_id`, `printer`, `low=1`). */
export function addressFilter(
	params: Pick<URLSearchParams, 'get'>
): Required<Pick<EquipmentFilter, 'category' | 'brand_id' | 'printer' | 'low'>> {
	return {
		category: (params.get('category') as EquipmentCategory | null) ?? '',
		brand_id: params.get('brand_id') ?? '',
		printer: params.get('printer') ?? '',
		low: params.get('low') === '1'
	};
}

/** "BUILD_PLATE" or "build plate" as "Build plate"; null for no kind. */
export function kindLabel(kind: string | null | undefined): string | null {
	if (!kind?.trim()) return null;
	// A code like BUILD_PLATE reads as words; AMS unit stays as written.
	const code = /_/.test(kind) && kind === kind.toUpperCase();
	const k = kind.replace(/_+/g, ' ').trim();
	const lower = code ? k.toLowerCase() : k;
	return lower.charAt(0).toUpperCase() + lower.slice(1);
}

/** What an item is, as far as its own fields go: its kind and name say so. */
export function partKind(e: Pick<Equipment, 'kind' | 'name'>): 'nozzle' | 'plate' | null {
	const text = `${e.kind ?? ''} ${e.name}`.toLowerCase().replace(/[_-]+/g, ' ');
	if (/\b(nozzle|hot ?end)/.test(text)) return 'nozzle';
	if (/\b(plate|bed|sheet)\b/.test(text)) return 'plate';
	return null;
}

/** "0.6 mm" for a nozzle with a size, "Textured PEI" for a plate with a surface. */
export function specLine(
	e: Pick<Equipment, 'nozzle_diameter_mm' | 'plate_surface'>
): string | null {
	return (
		[e.nozzle_diameter_mm != null ? `${e.nozzle_diameter_mm} mm` : null, e.plate_surface]
			.filter(Boolean)
			.join(' · ') || null
	);
}

/** "On Bambu X1C now", "For Bambu X1C" (a spare, or something that fits it), or "Any printer". */
export function printerLine(e: Pick<Equipment, 'printer_name' | 'installed'>): string {
	if (!e.printer_name) return 'Any printer';
	return e.installed ? `On ${e.printer_name} now` : `For ${e.printer_name}`;
}

/**
 * What is on each printer right now, by printer id: "0.6 mm Hardened nozzle",
 * "Textured PEI plate". Retired items are left out.
 */
export function fittedByPrinter(items: Equipment[]): Record<string, string[]> {
	const out: Record<string, string[]> = {};
	for (const e of items) {
		if (!e.printer_id || !e.installed || e.retired) continue;
		const spec = specLine(e);
		// The name often says the size already ("Hardened steel nozzle 0.4 mm").
		const said = spec !== null && e.name.toLowerCase().includes(spec.toLowerCase());
		(out[e.printer_id] ??= []).push(spec && !said ? `${e.name} (${spec})` : e.name);
	}
	return out;
}

/**
 * The installed nozzle that sets each printer's nozzle fields, by printer
 * id: the one saved last, among those that say whether they're hardened.
 */
export function nozzleSetters(items: Equipment[]): Record<string, string> {
	const out: Record<string, { name: string; at: string }> = {};
	for (const e of items) {
		if (!e.printer_id || !e.installed || e.retired || e.nozzle_hardened == null) continue;
		const was = out[e.printer_id];
		if (!was || e.updated_at > was.at) out[e.printer_id] = { name: e.name, at: e.updated_at };
	}
	return Object.fromEntries(Object.entries(out).map(([k, v]) => [k, v.name]));
}
