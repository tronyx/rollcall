// Color themes and light or dark mode, chosen on Settings › Appearance and
// kept in this browser. app.html applies the saved choice before the page
// paints, so there's no flash of the wrong colors.

export type Mode = 'system' | 'light' | 'dark';

export type Theme = {
	id: string;
	name: string;
	/** The accent, for the picker's swatch. app.css holds the full palette. */
	accent: string;
	/** The page background in dark mode, for the swatch and the browser bar. */
	night: string;
};

/** Themes in the colors of printer makers. Rollcall's own orange comes first. */
export const THEMES: Theme[] = [
	{ id: 'rollcall', name: 'Rollcall', accent: '#ea580c', night: '#020618' },
	{ id: 'bambu', name: 'Bambu Lab', accent: '#00ae42', night: '#0b0f0c' },
	{ id: 'prusa', name: 'Prusa', accent: '#fa6831', night: '#100c0b' },
	{ id: 'snapmaker', name: 'Snapmaker', accent: '#00a0d2', night: '#0a0e10' },
	{ id: 'elegoo', name: 'Elegoo', accent: '#2f6fed', night: '#0a0c12' },
	{ id: 'creality', name: 'Creality', accent: '#00b39b', night: '#0a0f0e' },
	{ id: 'anycubic', name: 'Anycubic', accent: '#7b4fd6', night: '#0e0b13' }
];

export const MODES: { id: Mode; label: string }[] = [
	{ id: 'system', label: 'Match device' },
	{ id: 'light', label: 'Light' },
	{ id: 'dark', label: 'Dark' }
];

const THEME_KEY = 'rollcall-theme';
const MODE_KEY = 'rollcall-mode';
const LIGHT_BAR = '#f8fafc';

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

/** Whether a mode ends up dark, given whether the device prefers dark. */
export function isDark(mode: Mode, deviceDark: boolean): boolean {
	return mode === 'dark' || (mode === 'system' && deviceDark);
}

function deviceDark(): boolean {
	return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches;
}

/** Puts a theme and mode on the page. */
export function apply(theme: Theme, mode: Mode) {
	const root = document.documentElement;
	const dark = isDark(mode, deviceDark());
	if (theme.id === 'rollcall') delete root.dataset.theme;
	else root.dataset.theme = theme.id;
	root.classList.toggle('dark', dark);
	root.style.colorScheme = dark ? 'dark' : 'light';
	document
		.querySelector('meta[name="theme-color"]')
		?.setAttribute('content', dark ? theme.night : LIGHT_BAR);
}

export function choose(theme: Theme, mode: Mode) {
	write(THEME_KEY, theme.id);
	write(MODE_KEY, mode);
	apply(theme, mode);
}

/** Follows the device between light and dark while the mode is "Match device". */
export function followDevice(): () => void {
	if (typeof matchMedia !== 'function') return () => {};
	const media = matchMedia('(prefers-color-scheme: dark)');
	const update = () => apply(savedTheme(), savedMode());
	media.addEventListener('change', update);
	return () => media.removeEventListener('change', update);
}
