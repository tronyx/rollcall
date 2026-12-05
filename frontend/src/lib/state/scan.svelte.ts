/** The last code a barcode scanner or the camera read, for the scan dialog. */
export const scanned = $state<{ text: string | null }>({ text: null });
