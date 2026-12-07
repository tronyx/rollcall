// Color themes, light or dark mode and workshop mode, chosen on Settings ›
// Appearance and kept in this browser. app.html applies the saved choice before
// the page paints, so there's no flash of the wrong colors.

export type Mode = 'system' | 'light' | 'dark';

export type Theme = {
	id: string;
	name: string;
	/** The accent, for the picker's swatch. app.css holds the full palette. */
	accent: string;
};

/** Themes in the colors of printer makers. Rollcall's own orange comes first. */
export const THEMES: Theme[] = [
	{ id: 'rollcall', name: 'Rollcall', accent: '#ea580c' },
	{ id: 'bambu', name: 'Bambu Lab', accent: '#00ae42' },
	{ id: 'prusa', name: 'Prusa', accent: '#fa6831' },
	{ id: 'snapmaker', name: 'Snapmaker', accent: '#00a0d2' },
	{ id: 'elegoo', name: 'Elegoo', accent: '#2f6fed' },
	{ id: 'creality', name: 'Creality', accent: '#00b39b' },
	{ id: 'anycubic', name: 'Anycubic', accent: '#7b4fd6' }
];

export const MODES: { id: Mode; label: string }[] = [
	{ id: 'system', label: 'Match device' },
	{ id: 'light', label: 'Light' },
	{ id: 'dark', label: 'Dark' }
];

/**
 * How wide the pages are on a big screen. Standard keeps lines easy to read;
 * wide and full use more of the screen, with more spool cards to a row.
 * Phones and small windows are the same in each.
 */
export type Width = 'standard' | 'wide' | 'full';

export const WIDTHS: { id: Width; label: string }[] = [
	{ id: 'standard', label: 'Standard' },
	{ id: 'wide', label: 'Wide' },
	{ id: 'full', label: 'Full' }
];

const THEME_KEY = 'rollcall-theme';
const MODE_KEY = 'rollcall-mode';
const CONTRAST_KEY = 'rollcall-contrast';
const WIDTH_KEY = 'rollcall-width';

function read(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function write(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {
		// A private window may refuse; the choice still holds until reload.
	}
}

function remove(key: string) {
	try {
		localStorage.removeItem(key);
	} catch {
		// As for write.
	}
}

export function themeById(id: string | null | undefined): Theme {
	return THEMES.find((t) => t.id === id) ?? THEMES[0];
}

export function savedTheme(): Theme {
	return themeById(read(THEME_KEY));
}

export function savedMode(): Mode {
	const m = read(MODE_KEY);
	return m === 'light' || m === 'dark' ? m : 'system';
}

/**
 * Workshop mode: larger type and controls and stronger contrast, for using
 * Rollcall at the printer. Off until someone turns it on.
 */
export function savedWorkshop(): boolean {
	return read(CONTRAST_KEY) === 'high';
}

export function savedWidth(): Width {
	const w = read(WIDTH_KEY);
	return w === 'wide' || w === 'full' ? w : 'standard';
}

/** Keeps a page width and puts it on the page (`data-width` on <html>, read by app.css). */
export function chooseWidth(width: Width) {
	const root = document.documentElement;
	if (width === 'standard') {
		remove(WIDTH_KEY);
		delete root.dataset.width;
	} else {
		write(WIDTH_KEY, width);
		root.dataset.width = width;
	}
}

/** Whether a mode ends up dark, given whether the device prefers dark. */
export function isDark(mode: Mode, deviceDark: boolean): boolean {
	return mode === 'dark' || (mode === 'system' && deviceDark);
}

function deviceDark(): boolean {
	return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches;
}

/** `#rrggbb` for three color channels of 0 to 255. */
export function hexColor(r: number, g: number, b: number): string {
	const part = (v: number) =>
		Math.min(255, Math.max(0, Math.round(v)))
			.toString(16)
			.padStart(2, '0');
	return `#${part(r)}${part(g)}${part(b)}`;
}

/**
 * The page's background as the browser paints it, as `#rrggbb`: the color for
 * the browser's own bar. Read from the page instead of kept in a list here, so
 * it can't drift from app.css. Null when it can't be read.
 */
function pageColor(): string | null {
	try {
		const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
		if (!ctx || !document.body) return null;
		ctx.canvas.width = ctx.canvas.height = 1;
		// The browser reports the color in whichever notation the CSS used;
		// painting one pixel with it turns any of them into plain red, green, blue.
		ctx.fillStyle = getComputedStyle(document.body).backgroundColor;
		ctx.fillRect(0, 0, 1, 1);
		const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
		return a === 255 ? hexColor(r, g, b) : null;
	} catch {
		return null;
	}
}

/** Puts a theme and mode on the page, and workshop mode on or off. */
export function apply(theme: Theme, mode: Mode, workshop = savedWorkshop()) {
	const root = document.documentElement;
	const dark = isDark(mode, deviceDark());
	if (theme.id === 'rollcall') delete root.dataset.theme;
	else root.dataset.theme = theme.id;
	if (workshop) root.dataset.contrast = 'high';
	else delete root.dataset.contrast;
	root.classList.toggle('dark', dark);
	root.style.colorScheme = dark ? 'dark' : 'light';
	// app.html sets a plain light or dark bar before the page paints; this is
	// the exact color of the theme now on.
	const bar = pageColor();
	if (bar) document.querySelector('meta[name="theme-color"]')?.setAttribute('content', bar);
}

export function choose(theme: Theme, mode: Mode, workshop = savedWorkshop()) {
	write(THEME_KEY, theme.id);
	write(MODE_KEY, mode);
	if (workshop) write(CONTRAST_KEY, 'high');
	else remove(CONTRAST_KEY);
	apply(theme, mode, workshop);
}

/** Follows the device between light and dark while the mode is "Match device". */
export function followDevice(): () => void {
	if (typeof matchMedia !== 'function') return () => {};
	const media = matchMedia('(prefers-color-scheme: dark)');
	const update = () => apply(savedTheme(), savedMode());
	media.addEventListener('change', update);
	return () => media.removeEventListener('change', update);
}
