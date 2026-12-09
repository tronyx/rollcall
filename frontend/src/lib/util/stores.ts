// Where people buy filament: suggested in a form's From field, after the
// stores you've typed before. Anything else can still be typed in, and is
// suggested from then on.
import { api } from '#lib/api/client.ts';

/** Popular places to buy filament: makers' own shops, filament stores, marketplaces and big-box stores. */
export const STORES: readonly string[] = [
	// Marketplaces and big-box stores
	'Amazon',
	'AliExpress',
	'eBay',
	'Temu',
	'Walmart',
	'Target',
	'Costco',
	'Best Buy',
	'Micro Center',
	'Newegg',
	'Home Depot',
	"Lowe's",
	'Staples',
	// Makers' own shops
	'Bambu Lab',
	'Prusa Research',
	'Creality',
	'Elegoo',
	'Anycubic',
	'Sunlu',
	'eSun',
	'Polymaker',
	'Overture',
	'Hatchbox',
	'MarsWork',
	'Jayo',
	'Kingroon',
	'Eryone',
	'Geeetech',
	'Flashforge',
	'Qidi Tech',
	'Snapmaker',
	'Sovol',
	'Duramic',
	'Siraya Tech',
	'Inland',
	'Proto-pasta',
	'Atomic Filament',
	'Push Plastic',
	'Keene Village Plastics',
	'3D-Fuel',
	'IC3D',
	'Fillamentum',
	'Spectrum Filaments',
	'Extrudr',
	'Das Filament',
	'Fiberlogy',
	'ColorFabb',
	'Formfutura',
	'FilaMatrix',
	// Filament and 3D printing stores
	'MatterHackers',
	'3DJake',
	'Printed Solid'
];

/** The stores you've typed before, then the built-in ones, each once. */
export async function storeSuggestions(): Promise<string[]> {
	const used = await api.stores().catch(() => []);
	return mergeStores(used, STORES);
}

/** Joins lists of names, first come first, without repeats in any case. */
export function mergeStores(...lists: readonly (readonly string[])[]): string[] {
	const seen = new Set<string>();
	const out: string[] = [];
	for (const list of lists)
		for (const name of list) {
			const key = name.trim().toLowerCase();
			if (!key || seen.has(key)) continue;
			seen.add(key);
			out.push(name.trim());
		}
	return out;
}
