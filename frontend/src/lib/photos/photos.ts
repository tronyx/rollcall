// The makers' own product photos of the common printers, for the printer
// details pop-up. Each is named after its model's drawing in
// #lib/drawings/catalog.ts, so the same matching of a typed name finds both.
// They belong to their makers, not to Rollcall: see README.md here.

import { drawingStem, type Kind } from '#lib/drawings/catalog.ts';

// Only the addresses are built in; the browser fetches a photo when it shows it.
const files = import.meta.glob('./printers/*.webp', {
	query: '?url',
	import: 'default',
	eager: true
}) as Record<string, string>;

/** The address of the maker's photo of a model, or null if we have none. */
export function makerPhoto(kind: Kind, model: string | null): string | null {
	if (kind !== 'printer') return null;
	return files[`./printers/${drawingStem(kind, model)}.webp`] ?? null;
}
