// The values of a brand's own preset in the slicers, for a filament of that
// brand (slicer-data/brands.json, made by scripts/slicer-presets.py).

import type { Filament } from '../api/types.ts';
import { nearestNozzle, slicerFilamentType, type Slicer } from './slicer.ts';

/** One of a product's presets. Without printers, it's for any printer. */
type BrandPreset = [
	slicer: Slicer,
	name: string,
	printers: number[],
	settings: Record<string, string[]>,
	/** The types of extruder that the longer lists in `settings` are for. */
	variants: string[]
];

export interface BrandData {
	/** Each slicer's release. */
	versions: Record<Slicer, string>;
	/** The release of the Open Filament Database the links are from. */
	database: string;
	/** Printers with a nozzle, as the slicers name them. */
	printers: string[];
	/** The highest max volumetric speed of any preset, for each type of extruder. */
	fastest: [material: string, printer: number, speeds: Record<string, string>][];
	products: [brand: string, name: string, material: string, presets: BrandPreset[]][];
	/** What the Open Filament Database calls a product, and where it is in `products`. */
	links: [brand: string, name: string, product: number][];
}

export interface BrandValues {
	slicer: Slicer;
	/** The preset they're from, such as "eSUN PLA+ @System". */
	preset: string;
	/** By the slicer's name for the setting, with one value or one for each type of extruder. */
	settings: Record<string, string[]>;
}

/** The brands' presets. They're only downloaded when something asks for them. */
export async function loadBrands(): Promise<BrandData> {
	return (await import('../slicer-data/brands.json')).default as unknown as BrandData;
}

/** Other names a brand goes by. */
const ALIASES: Record<string, string> = { bambu: 'bambulab', coex3d: 'coex', esun3d: 'esun' };
/** Polymaker's lines, which are also listed as brands. */
const POLYMAKER_LINES = ['fiberon', 'panchroma', 'polylite', 'polymax', 'polysonic', 'polyterra'];

function brandKey(brand: string): string {
	const key = brand.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
	return ALIASES[key] ?? key;
}

const isLine = (brand: string) => POLYMAKER_LINES.includes(brandKey(brand));

/** The brand whose products these are: Polymaker's for PolyLite. */
const makerKey = (brand: string) => (isLine(brand) ? 'polymaker' : brandKey(brand));

/** Its words, each once and in any order, with the different ways to write one made the same. */
function words(text: string): Set<string> {
	const plain = text
		.toLowerCase()
		.replace(/\bhigh[\s-]?speed\b/g, 'hs')
		.replace(/\bprofessional\b/g, 'pro')
		.replace(/\bplus\b/g, '+');
	return new Set(plain.match(/[\p{L}\p{N}]+(?:\.\d+)?|\+/gu) ?? []);
}

/** A product's words without the brand's, as one text to compare. */
function productKey(brand: string, product: string): string {
	// The line is part of the product: PolyLite PLA isn't PolySonic PLA.
	const skip = new Set(isLine(brand) ? [] : words(brand));
	return [...words(product)]
		.filter((w) => !skip.has(w) && !['filament', 'polymaker', 'bambu'].includes(w))
		.sort()
		.join(' ');
}

/** The brand's product this filament is, if it's sure. */
function findProducts(data: BrandData, filament: Filament): BrandData['products'] {
	const material = slicerFilamentType(filament.material_code);
	if (!material) return [];
	const name = filament.product_name ?? filament.material_code;

	const linked = data.links
		.filter(
			([b, n]) =>
				brandKey(b) === brandKey(filament.brand_name) &&
				n.toLowerCase() === name.trim().toLowerCase()
		)
		.map(([, , i]) => data.products[i])
		.filter(([, , m]) => m === material);
	if (linked.length) return linked;

	const own = data.products.filter(
		([b, , m]) => m === material && makerKey(b) === makerKey(filament.brand_name)
	);
	// A filament of the brand "PolyLite" can be called just "PETG".
	const full = isLine(filament.brand_name) ? `${filament.brand_name} ${name}` : name;
	const named = (text: string) => {
		const key = productKey(filament.brand_name, text);
		return own.filter(([b, n]) => productKey(b, n) === key);
	};
	const withMaterial = named(`${full} ${filament.material_code}`);
	// The name alone has to say more than the material: a matte PLA called
	// "PLA" isn't the brand's plain PLA.
	const plain = words(`${material} ${filament.brand_name} filament`);
	const saysMore = [...words(name)].some((w) => !plain.has(w));
	return withMaterial.length || !saysMore ? withMaterial : named(full);
}

const SPEED = 'filament_max_volumetric_speed';

/**
 * What the brand's own preset has for this filament. One for the printer and
 * nozzle comes before one for any printer. `machine` is the slicers' name for a
 * Bambu Lab printer, and `variants` its types of extruder.
 */
export function matchBrand(
	data: BrandData,
	filament: Filament,
	machine: string | null,
	nozzleMm: number,
	variants: string[] = ['Direct Drive Standard']
): BrandValues | null {
	const nozzle = nearestNozzle(nozzleMm);
	const printer = machine ? data.printers.indexOf(`${machine} ${nozzle} nozzle`) : -1;
	const presets = findProducts(data, filament).flatMap(([, , , p]) => p);
	const exact = printer < 0 ? undefined : presets.find(([, , p]) => p.includes(printer));
	const found = exact ?? presets.find(([, , p]) => !p.length);
	if (!found) return null;

	const [slicer, name, , own, ownVariants] = found;
	const settings: Record<string, string[]> = {};
	for (const [key, value] of Object.entries(own)) {
		settings[key] =
			value.length > 1
				? variants.map((v) => value[Math.max(ownVariants.indexOf(v), 0)] ?? value[0])
				: value;
	}
	// The data leaves out what's the same: a first layer like the rest, and a
	// smooth plate like the textured one.
	const same = (key: string, as: string) => {
		if (!settings[key] && settings[as]) settings[key] = settings[as];
	};
	if (!settings.hot_plate_temp) {
		same('hot_plate_temp_initial_layer', 'textured_plate_temp_initial_layer');
		same('hot_plate_temp', 'textured_plate_temp');
	}
	for (const key of ['nozzle_temperature', 'textured_plate_temp', 'hot_plate_temp'])
		same(`${key}_initial_layer`, key);

	const speeds = settings[SPEED];
	if (speeds && !exact && nozzle === 0.2) {
		// It's for a 0.4 mm nozzle, and far too fast for this one.
		delete settings[SPEED];
	} else if (speeds) {
		const material = slicerFilamentType(filament.material_code);
		const top = data.fastest.find(([m, p]) => m === material && p === printer)?.[2];
		// Never faster than the slicers themselves go with the material there.
		if (top)
			settings[SPEED] = variants.map((v, i) =>
				String(Math.min(Number(speeds[i] ?? speeds[0]), Number(top[v] ?? Infinity)))
			);
	}
	return { slicer, preset: name, settings };
}
