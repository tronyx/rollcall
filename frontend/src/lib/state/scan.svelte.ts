/** The last code a barcode scanner or the camera read, for the scan dialog. */
export const scanned = $state<{ text: string | null }>({ text: null });

/**
 * A barcode Rollcall didn't know, to link to the filament of the spool added
 * for it: the Spools page opens "Add spool" for it and links it on save.
 */
export const addingFor = $state<{ code: string | null }>({ code: null });
