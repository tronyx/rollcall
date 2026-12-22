// The service worker: what makes Rollcall installable as an app and lets it
// open without waiting for its own files.
//
// It keeps the app's own files (scripts, styles, icons) and nothing else: what
// starts the app when a version is installed, the rest when it's first used.
// Everything that comes from the server (the API, photos, model files,
// downloads) goes straight to the network as if this worker weren't here, and
// so does every page: the worker only steps in when a page can't be loaded, to
// say the server can't be reached. Each build has its own cache, so a new
// version never reads an old one's files. The rules are in
// src/lib/util/appShell.ts.

import { dev, version } from '$app/env';
import { assets, immutable } from '$app/manifest';
import { self } from '$app/service-worker';
import startupFiles from 'virtual:rollcall-startup';
import {
	OFFLINE_PAGE,
	cacheName,
	handling,
	keepable,
	laterFiles,
	serverDown,
	shellFiles,
	staleCaches
} from '../lib/util/appShell.ts';

const CACHE = cacheName(version);
// What the entry and the root layout import as they load, from the build
// (vite.config.ts).
const STARTUP = new Set(startupFiles);
// Under the development server nothing is kept: files change as they're edited.
const FILES = dev ? [] : shellFiles(immutable, assets, STARTUP);
const SHELL = new Set(FILES);
const LATER = new Set(dev ? [] : laterFiles(immutable, STARTUP));

// A new version: fetch its files into its own cache. It then waits until the
// pages using the old version are gone, or until one of them says to go ahead.
self.addEventListener('install', (event) => {
	event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)));
});

self.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			const old = staleCaches(await caches.keys(), version);
			await Promise.all(old.map((name) => caches.delete(name)));
			await self.clients.claim();
		})()
	);
});

// "Reload" on the new-version notice (src/lib/state/install.svelte.ts).
self.addEventListener('message', (event) => {
	if (event.data === 'skip-waiting') self.skipWaiting();
});

self.addEventListener('fetch', (event) => {
	const how = handling(event.request, self.registration.scope, SHELL, LATER);
	if (how === 'shell') event.respondWith(fromShell(event.request));
	else if (how === 'later') event.respondWith(keptOnUse(event));
	else if (how === 'page') event.respondWith(pageOrOffline(event.request));
	// Anything else: not answered here, so the browser does what it always does.
});

async function fromShell(request: Request): Promise<Response> {
	const cache = await caches.open(CACHE);
	return (await cache.match(request, { ignoreSearch: true })) ?? fetch(request);
}

// A built file not kept at install: named by its contents, so the one in
// the cache is always right. Kept the first time it comes back whole, after
// the page has it: a cache that can't take it (a full disk) costs nothing.
async function keptOnUse(event: FetchEvent): Promise<Response> {
	const { request } = event;
	const cache = await caches.open(CACHE);
	const kept = await cache.match(request, { ignoreSearch: true });
	if (kept) return kept;
	const answer = await fetch(request);
	if (keepable(answer)) {
		event.waitUntil(cache.put(request, answer.clone()).catch(() => {}));
	}
	return answer;
}

async function pageOrOffline(request: Request): Promise<Response> {
	let answer: Response | undefined;
	try {
		answer = await fetch(request);
		if (!serverDown(answer.status)) return answer;
	} catch {
		// No answer at all: the offline page below.
	}
	const cache = await caches.open(CACHE);
	return (await cache.match(OFFLINE_PAGE)) ?? answer ?? Response.error();
}
