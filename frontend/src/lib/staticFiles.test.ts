// The files in static/ and what points at them: the page's head, the web app
// manifest and the offline page. A link to a file that isn't there fails
// quietly in a browser, so it is checked here.
import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';

const at = (path: string) => new URL(path, import.meta.url);
const html = readFileSync(at('../app.html'), 'utf8');
const manifest = JSON.parse(readFileSync(at('../../static/manifest.webmanifest'), 'utf8'));
const offline = readFileSync(at('../../static/offline.html'), 'utf8');
const inStatic = (name: string) => existsSync(at(`../../static/${name}`));

/** Width and height of a PNG, from its header. */
function pngSize(name: string): string {
	const png = readFileSync(at(`../../static/${name}`));
	return `${png.readUInt32BE(16)}x${png.readUInt32BE(20)}`;
}

describe('app.html', () => {
	it('links only static files that exist', () => {
		const linked = [...html.matchAll(/%sveltekit\.assets%\/([^"]+)"/g)].map((m) => m[1]);
		expect(linked).toContain('manifest.webmanifest');
		for (const name of linked) expect(inStatic(name), name).toBe(true);
	});
});

describe('the web app manifest', () => {
	it('opens Rollcall in its own window', () => {
		expect(manifest.name).toBe('Rollcall');
		expect(manifest.display).toBe('standalone');
		expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/);
		expect(manifest.background_color).toMatch(/^#[0-9a-f]{6}$/);
	});

	// Addresses relative to the manifest hold wherever Rollcall is served
	// (BASE_PATH); one that starts with a slash would point at the wrong place.
	it('uses addresses relative to itself', () => {
		const urls = [
			manifest.start_url,
			manifest.scope,
			...manifest.icons.map((i: { src: string }) => i.src),
			...manifest.shortcuts.flatMap((s: { url: string; icons: { src: string }[] }) => [
				s.url,
				...s.icons.map((i) => i.src)
			])
		];
		for (const url of urls) expect(url, url).not.toMatch(/^\/|^https?:/);
	});

	it('has icons of the sizes it says, one of them maskable', () => {
		for (const icon of manifest.icons) {
			expect(inStatic(icon.src), icon.src).toBe(true);
			expect(pngSize(icon.src), icon.src).toBe(icon.sizes);
		}
		const sizes = (purpose: string) =>
			manifest.icons
				.filter((i: { purpose: string }) => i.purpose === purpose)
				.map((i: { sizes: string }) => i.sizes);
		expect(sizes('any')).toEqual(expect.arrayContaining(['192x192', '512x512']));
		expect(sizes('maskable')).toContain('512x512');
	});

	it('has shortcuts to pages that exist, and no more than a launcher shows', () => {
		expect(manifest.shortcuts.length).toBeGreaterThan(0);
		// Android shows at most four.
		expect(manifest.shortcuts.length).toBeLessThanOrEqual(4);
		for (const s of manifest.shortcuts) {
			const [route, query] = s.url.replace(/^\.\//, '').split('?');
			const file = route ? `../routes/${route}/+page.svelte` : '../routes/+page.svelte';
			expect(existsSync(at(file)), s.url).toBe(true);
			// What a shortcut asks the page to open is something the page knows.
			if (query) expect(readFileSync(at(file), 'utf8'), s.url).toContain(`'${query}'`);
		}
	});
});

describe('the offline page', () => {
	// It is shown at the address of whichever page failed to load, so a
	// relative address in it would point somewhere different each time.
	it('stands alone', () => {
		expect(offline).not.toMatch(/<link[^>]+href=/);
		expect(offline).not.toMatch(/<script[^>]+src=/);
		expect(offline).not.toMatch(/<img[^>]+src=/);
		expect(offline).toContain('<a href="">');
	});

	it('follows the light or dark mode saved by the app', () => {
		expect(offline).toContain("localStorage.getItem('rollcall-mode')");
	});
});

describe('static files', () => {
	it('are all used by something', () => {
		const prints = readFileSync(at('./components/prints/SlicerScriptHelp.svelte'), 'utf8');
		const nav = readFileSync(at('./components/AppNav.svelte'), 'utf8');
		const readme = readFileSync(at('../../../README.md'), 'utf8');
		const users = [html, offline, JSON.stringify(manifest), prints, nav, readme].join('\n');
		for (const name of readdirSync(at('../../static/'))) {
			if (name === 'manifest.webmanifest' || name === 'offline.html') continue;
			expect(users.includes(name), `${name} is not referenced`).toBe(true);
		}
	});
});
