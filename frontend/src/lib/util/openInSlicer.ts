// The slicers a model file can be opened in from its page, and the link
// each one opens. The file is fetched from a link Rollcall makes for a few
// minutes, so the slicer needs no sign-in.

export interface Slicer {
	id: string;
	name: string;
	/** Said under its name in the menu. */
	note?: string;
	/** Can't open a link: the file is downloaded to open in it. */
	download?: true;
}

export const SLICERS: Slicer[] = [
	{ id: 'bambustudio', name: 'Bambu Studio', note: 'It may ask whether to trust the link.' },
	{ id: 'orcaslicer', name: 'OrcaSlicer', note: 'Also Anycubic Slicer Next.' },
	{ id: 'cura', name: 'UltiMaker Cura' },
	{ id: 'elegooslicer', name: 'ElegooSlicer' },
	{ id: 'snapmaker-orca', name: 'Snapmaker Orca' },
	{ id: 'crealityprint', name: 'Creality Print' },
	{ id: 'qidistudio', name: 'QIDI Studio', note: 'It may ask whether to trust the link.' },
	{
		id: 'prusaslicer',
		name: 'PrusaSlicer',
		note: 'It only opens links from Printables, so this downloads the file to open in it.',
		download: true
	}
];

/** The link scheme of each slicer that opens one, where it isn't its id. */
const SCHEMES: Record<string, string> = { crealityprint: 'crealityprintlink' };
/** On macOS these take the file's address straight after the scheme. */
const MAC_SCHEMES: Record<string, string> = {
	bambustudio: 'bambustudioopen',
	qidistudio: 'qidistudioopen'
};

/** The link that opens `fileUrl` in a slicer; null for one that can't open a link. */
export function slicerLink(id: string, fileUrl: string, mac: boolean): string | null {
	const slicer = SLICERS.find((s) => s.id === id);
	if (!slicer || slicer.download) return null;
	const file = encodeURIComponent(fileUrl);
	if (mac && MAC_SCHEMES[id]) return `${MAC_SCHEMES[id]}://${file}`;
	return `${SCHEMES[id] ?? id}://open?file=${file}`;
}

/** Whether a user agent is a Mac's (not an iPhone's or iPad's). */
export function isMac(userAgent: string): boolean {
	return /Macintosh|Mac OS X/.test(userAgent) && !/iPhone|iPad|iPod/.test(userAgent);
}

type Storage = Pick<globalThis.Storage, 'getItem' | 'setItem'>;
const KEY = 'rollcall-slicer';

/** The slicer last opened in this browser, or the first. */
export function rememberedSlicer(storage: Storage | null): Slicer {
	let id: string | null = null;
	try {
		id = storage?.getItem(KEY) ?? null;
	} catch {
		// Storage can be turned off.
	}
	return SLICERS.find((s) => s.id === id && !s.download) ?? SLICERS[0];
}

/** Remembers a slicer opened, for the button next time. */
export function rememberSlicer(id: string, storage: Storage | null): void {
	if (!SLICERS.some((s) => s.id === id && !s.download)) return;
	try {
		storage?.setItem(KEY, id);
	} catch {
		// Storage can be turned off or full.
	}
}
