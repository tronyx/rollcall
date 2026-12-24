/** The last code a barcode scanner or the camera read, for the scan dialog. */
export const scanned = $state<{ text: string | null }>({ text: null });

/**
 * A page that wants the scans for itself, such as a stocktake, which marks
 * each spool scanned as seen instead of opening it. Set it while the page
 * shows and clear it when it goes.
 */
export const scanTaker: { take: ((text: string) => void) | null } = { take: null };

/** Hands a scan to the page that takes them; false when none does. */
export function takeScan(text: string): boolean {
	if (!scanTaker.take) return false;
	scanTaker.take(text);
	return true;
}

import type { CatalogMatch, FilamentLook, ParseDraft } from '#lib/api/types.ts';

/**
 * A barcode Rollcall didn't know, to link to the filament of the spool added
 * for it: the Spools page opens "Add spool" for it (filled in from `match`,
 * the catalog filament it's on, if there's one) and links it on save.
 */
export const addingFor = $state<{ code: string | null; match: CatalogMatch | null }>({
	code: null,
	match: null
});

/** A filament read from a tag Rollcall didn't write: the Spools page opens "Add spool" filled in from it. */
export const addingFromTag = $state<{ draft: (ParseDraft & FilamentLook) | null }>({
	draft: null
});
