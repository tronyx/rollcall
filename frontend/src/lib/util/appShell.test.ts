import { describe, expect, it } from 'vitest';
import {
	OFFLINE_PAGE,
	SERVER_PATHS,
	cacheName,
	handling,
	serverDown,
	shellFiles,
	staleCaches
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

describe('shellFiles', () => {
	it('keeps the build and the static files the interface uses', () => {
		const files = shellFiles(
			[{ path: '_app/immutable/entry/start.abc123.js' }, { path: '/_app/immutable/x.js' }],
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
			'_app/immutable/x.js',
			'favicon.svg',
			'icon-192.png',
			OFFLINE_PAGE
		]);
	});

	it('lists a file once and leaves source maps out', () => {
		expect(shellFiles([{ path: 'a.js' }, { path: 'a.js' }, { path: 'a.js.map' }], [])).toEqual([
			'a.js'
		]);
	});
});

describe('handling', () => {
	const scope = 'https://rollcall.example/';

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
