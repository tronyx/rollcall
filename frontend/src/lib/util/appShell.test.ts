import { describe, expect, it } from 'vitest';
import {
	OFFLINE_PAGE,
	SERVER_PATHS,
	cacheName,
	handling,
	keepable,
	laterFiles,
	serverDown,
	shellFiles,
	staleCaches,
	startupFiles
} from './appShell.ts';

const shell = new Set([
	'_app/immutable/entry/start.abc123.js',
	'_app/immutable/assets/0.def456.css',
	'favicon.svg',
	'manifest.webmanifest',
	OFFLINE_PAGE
]);
const get = (url: string, mode = 'cors') => ({ method: 'GET', url, mode });

describe('cacheName and staleCaches', () => {
	it('names one cache per build', () => {
		expect(cacheName('1')).not.toBe(cacheName('2'));
	});

	it('finds the caches of other builds and nothing else', () => {
		const names = [cacheName('1'), cacheName('2'), cacheName('3'), 'someone-elses-cache'];
		expect(staleCaches(names, '2')).toEqual([cacheName('1'), cacheName('3')]);
		expect(staleCaches([cacheName('2')], '2')).toEqual([]);
	});
});

describe('startupFiles', () => {
	const at = (name: string) => `_app/immutable/${name}`;
	it('follows what the entry and root pages import as they load, not later', () => {
		const files = startupFiles([
			{ fileName: at('entry/start.a.js'), imports: [at('chunks/runtime.js')] },
			{ fileName: at('entry/app.b.js'), imports: [at('chunks/runtime.js'), at('chunks/ui.js')] },
			{ fileName: at('nodes/0.c.js'), imports: [at('chunks/ui.js'), at('chunks/icons.js')] },
			{ fileName: at('nodes/1.d.js'), imports: [] },
			{ fileName: at('chunks/runtime.js'), imports: [] },
			{ fileName: at('chunks/ui.js'), imports: [at('chunks/runtime.js')] },
			{ fileName: at('chunks/icons.js'), imports: [] },
			// Another page, and what it loads: later.
			{ fileName: at('nodes/12.e.js'), imports: [at('chunks/three.js')] },
			{ fileName: at('chunks/three.js'), imports: [] }
		]);
		expect(files).toEqual([
			at('chunks/icons.js'),
			at('chunks/runtime.js'),
			at('chunks/ui.js'),
			at('entry/app.b.js'),
			at('entry/start.a.js'),
			at('nodes/0.c.js'),
			at('nodes/1.d.js')
		]);
	});

	it('keeps them at install, and only the rest for later', () => {
		const built = [
			{ path: at('chunks/ui.js') },
			{ path: at('chunks/three.js') },
			{ path: at('entry/app.b.js') }
		];
		const startup = new Set([at('chunks/ui.js'), at('entry/app.b.js')]);
		expect(shellFiles(built, [], startup)).toEqual([at('chunks/ui.js'), at('entry/app.b.js')]);
		expect(laterFiles(built, startup)).toEqual([at('chunks/three.js')]);
	});
});

describe('keepable', () => {
	const answer = (
		over: Partial<{ status: number; type: string; redirected: boolean }>,
		kind = 'text/javascript'
	) => ({
		status: 200,
		type: 'basic',
		redirected: false,
		headers: new Headers({ 'content-type': kind }),
		...over
	});
	it('keeps the file itself, whole', () => {
		expect(keepable(answer({}))).toBe(true);
		expect(keepable(answer({}, 'font/woff2'))).toBe(true);
	});
	it('keeps no page put in its place, part of one, or one from elsewhere', () => {
		expect(keepable(answer({}, 'text/html; charset=utf-8'))).toBe(false);
		expect(keepable(answer({ redirected: true }))).toBe(false);
		expect(keepable(answer({ status: 206 }))).toBe(false);
		expect(keepable(answer({ status: 404 }))).toBe(false);
		expect(keepable(answer({ type: 'opaque', status: 0 }))).toBe(false);
	});
});

describe('shellFiles', () => {
	it('keeps what starts the app and the static files the interface uses', () => {
		const files = shellFiles(
			[
				{ path: '_app/immutable/entry/start.abc123.js' },
				{ path: '/_app/immutable/entry/app.def.js' },
				{ path: '_app/immutable/nodes/0.aaa.js' },
				{ path: '_app/immutable/nodes/1.bbb.js' },
				{ path: '_app/immutable/assets/0.ccc.css' },
				{ path: '_app/immutable/assets/inter-latin-wght-normal.ddd.woff2' },
				{ path: '_app/immutable/assets/inter-latin-ext-wght-normal.eee.woff2' }
			],
			[
				{ path: 'favicon.svg' },
				{ path: '/icon-192.png' },
				{ path: OFFLINE_PAGE },
				{ path: 'logo.svg' },
				{ path: 'rollcall-print.py' }
			]
		);
		expect(files).toEqual([
			'_app/immutable/entry/start.abc123.js',
			'_app/immutable/entry/app.def.js',
			'_app/immutable/nodes/0.aaa.js',
			'_app/immutable/nodes/1.bbb.js',
			'_app/immutable/assets/0.ccc.css',
			'_app/immutable/assets/inter-latin-wght-normal.ddd.woff2',
			'_app/immutable/assets/inter-latin-ext-wght-normal.eee.woff2',
			'favicon.svg',
			'icon-192.png',
			OFFLINE_PAGE
		]);
	});

	it('leaves the rest of the build until it is used', () => {
		// The 3D viewer, the camera scanner and invoices are big, and most
		// people never open them; other pages and alphabets likewise.
		const files = shellFiles(
			[
				{ path: '_app/immutable/chunks/three.abc.js' },
				{ path: '_app/immutable/nodes/12.abc.js' },
				{ path: '_app/immutable/assets/inter-cyrillic-wght-normal.abc.woff2' },
				{ path: '_app/immutable/assets/jetbrains-mono-greek-wght-normal.abc.woff2' }
			],
			[]
		);
		expect(files).toEqual([]);
	});

	it('leaves out what Python leaves beside the slicer script', () => {
		// Running rollcall-print.py from static/ writes a __pycache__ there,
		// which the build copies with the rest.
		const statics = [
			{ path: 'favicon.svg' },
			{ path: '__pycache__/rollcall-print.cpython-313.pyc' },
			{ path: 'stray.pyc' }
		];
		expect(shellFiles([], statics)).toEqual(['favicon.svg']);
	});

	it('lists a file once and leaves source maps out', () => {
		const css = '_app/immutable/assets/a.css';
		expect(shellFiles([{ path: css }, { path: css }, { path: `${css}.map` }], [])).toEqual([css]);
	});
});

describe('handling', () => {
	const scope = 'https://rollcall.example/';

	it('keeps the rest of this build once it is used', () => {
		const later = new Set(
			laterFiles([
				{ path: '_app/immutable/chunks/three.abc.js' },
				{ path: '_app/immutable/nodes/12.abc.js' },
				{ path: '_app/immutable/entry/start.abc123.js' }
			])
		);
		expect([...later]).toEqual([
			'_app/immutable/chunks/three.abc.js',
			'_app/immutable/nodes/12.abc.js'
		]);
		const how = (path: string) => handling(get(`${scope}${path}`), scope, shell, later);
		expect(how('_app/immutable/chunks/three.abc.js')).toBe('later');
		expect(how('_app/immutable/nodes/12.abc.js')).toBe('later');
		// Another build's file, or not the build's at all: the server's to answer.
		expect(how('_app/immutable/chunks/old.js')).toBe('network');
		expect(how('_app/version.json')).toBe('network');
	});

	it('answers its own files from the cache', () => {
		expect(handling(get(`${scope}_app/immutable/assets/0.def456.css`), scope, shell)).toBe('shell');
		expect(handling(get(`${scope}favicon.svg?v=2`, 'no-cors'), scope, shell)).toBe('shell');
	});

	it('opens pages from the network, with the offline page behind them', () => {
		expect(handling(get(scope, 'navigate'), scope, shell)).toBe('page');
		expect(
			handling(get(`${scope}spools/0198c0de-0000-7000-8000-000000000001`, 'navigate'), scope, shell)
		).toBe('page');
		expect(handling(get(`${scope}settings?x=1#appearance`, 'navigate'), scope, shell)).toBe('page');
	});

	it('never touches the API, photos, exports or metrics', () => {
		for (const path of [
			'api/spools',
			'api/auth/status',
			'api/photos/0198c0de/file',
			'api/spools/export.csv',
			'api/events',
			'API/spools',
			'api',
			'metrics'
		]) {
			expect(handling(get(scope + path), scope, shell)).toBe('network');
			// Not even when opened in a tab, as a download or an image is.
			expect(handling(get(scope + path, 'navigate'), scope, shell)).toBe('network');
		}
		expect(SERVER_PATHS).toContain('api');
	});

	it('leaves writes alone', () => {
		for (const method of ['POST', 'PUT', 'DELETE', 'HEAD']) {
			expect(handling({ method, url: `${scope}api/spools`, mode: 'cors' }, scope, shell)).toBe(
				'network'
			);
			expect(handling({ method, url: scope, mode: 'navigate' }, scope, shell)).toBe('network');
		}
	});

	it('leaves other sites alone', () => {
		expect(handling(get('https://shop.example/photo.jpg', 'no-cors'), scope, shell)).toBe(
			'network'
		);
		expect(handling(get('https://shop.example/', 'navigate'), scope, shell)).toBe('network');
		expect(handling(get('http://rollcall.example/favicon.svg'), scope, shell)).toBe('network');
	});

	it('leaves files that are not its own to the server', () => {
		// A missing chunk of an older build must be a real 404, not the offline page.
		expect(handling(get(`${scope}_app/immutable/chunks/old.js`), scope, shell)).toBe('network');
		expect(handling(get(`${scope}_app/version.json`), scope, shell)).toBe('network');
		expect(handling(get(`${scope}rollcall-print.py`, 'navigate'), scope, shell)).toBe('network');
		expect(handling(get(`${scope}service-worker.js`), scope, shell)).toBe('network');
	});

	it('works the same under a base path', () => {
		const base = 'https://home.example/rollcall/';
		expect(handling(get(`${base}favicon.svg`), base, shell)).toBe('shell');
		expect(handling(get(`${base}prints`, 'navigate'), base, shell)).toBe('page');
		expect(handling(get(`${base}api/spools`), base, shell)).toBe('network');
		expect(handling(get(`${base}api/spools`, 'navigate'), base, shell)).toBe('network');
		// Another app on the same host is none of its business.
		expect(handling(get('https://home.example/favicon.svg'), base, shell)).toBe('network');
		expect(handling(get('https://home.example/other/', 'navigate'), base, shell)).toBe('network');
	});

	it('does nothing with an address it cannot read', () => {
		expect(handling(get('not a url'), scope, shell)).toBe('network');
	});
});

describe('serverDown', () => {
	it('is what a proxy answers while Rollcall is stopped', () => {
		expect([502, 503, 504].every(serverDown)).toBe(true);
		expect([200, 304, 401, 404, 500].some(serverDown)).toBe(false);
	});
});
