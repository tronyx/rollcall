// What the service worker (src/service-worker/index.ts) keeps and answers,
// kept here as plain functions so they can be tested.
//
// The worker keeps the app's own files (its scripts, styles and icons) so the
// installed app opens fast and can say "can't reach the server" by itself. It
// never keeps or answers anything from the server's side: the API, photos,
// downloads and the pages themselves always come from the network.

/** First path segments that belong to the server. Never cached, never answered. */
export const SERVER_PATHS = ['api', 'metrics'];

/** Static files that aren't part of the app's own interface. */
const NOT_SHELL = ['logo.svg', 'rollcall-print.py'];

/** What Python leaves beside rollcall-print.py when it's run from static/. */
const fromPython = (p: string) => p.startsWith('__pycache__/') || p.endsWith('.pyc');

/** The page shown when the server can't be reached. */
export const OFFLINE_PAGE = 'offline.html';

const CACHE_PREFIX = 'rollcall-shell-';

/** One cache per build, so a new version never reads an old version's files. */
export function cacheName(version: string): string {
	return CACHE_PREFIX + version;
}

/** The caches of other builds, to delete once this build has taken over. */
export function staleCaches(names: string[], version: string): string[] {
	return names.filter((n) => n.startsWith(CACHE_PREFIX) && n !== cacheName(version));
}

/** Where the build's files are, named by their contents. */
const BUILT = '_app/immutable/';

/**
 * Whether a built file is one every page starts with: the entry, the layout
 * and error pages, the styles and the Latin fonts. The rest (other pages,
 * the 3D viewer, the camera scanner, invoices, other alphabets) is kept the
 * first time it's used, so installing a version doesn't fetch it all.
 */
function startsTheApp(path: string): boolean {
	const name = path.slice(BUILT.length);
	return (
		name.startsWith('entry/') ||
		/^nodes\/[01]\./.test(name) ||
		name.endsWith('.css') ||
		/-latin(-ext)?-wght[^/]*\.woff2$/.test(name)
	);
}

/**
 * The files to keep when a version is installed: the built files that start
 * the app (named by their contents) and the static files the interface uses.
 * Paths are relative to where Rollcall is served, so they hold under any
 * `BASE_PATH`.
 */
export function shellFiles(built: { path: string }[], statics: { path: string }[]): string[] {
	const rel = (p: string) => p.replace(/^\/+/, '');
	const files = [
		...built.map((f) => rel(f.path)).filter((p) => !p.startsWith(BUILT) || startsTheApp(p)),
		...statics.map((f) => rel(f.path)).filter((p) => !NOT_SHELL.includes(p) && !fromPython(p))
	];
	return [...new Set(files)].filter((p) => p !== '' && !p.endsWith('.map'));
}

/** The built files kept the first time they're used, not at install. */
export function laterFiles(built: { path: string }[]): string[] {
	const rel = (p: string) => p.replace(/^\/+/, '');
	return built
		.map((f) => rel(f.path))
		.filter((p) => p.startsWith(BUILT) && !startsTheApp(p) && !p.endsWith('.map'));
}

/** How the worker treats a request. */
export type Handling =
	/** One of the app's own files: from the cache, else the network. */
	| 'shell'
	/** Another built file: from the cache, else the network, kept for next time. */
	| 'later'
	/** Opening a page of the app: the network, and the offline page if it fails. */
	| 'page'
	/** Everything else: left to the browser, as if there were no worker. */
	| 'network';

export function handling(
	request: { method: string; url: string; mode?: string },
	scope: string,
	shell: ReadonlySet<string>,
	later: ReadonlySet<string> = new Set()
): Handling {
	if (request.method !== 'GET') return 'network';
	let url: URL, root: URL;
	try {
		url = new URL(request.url);
		root = new URL(scope);
	} catch {
		return 'network';
	}
	if (url.origin !== root.origin || !url.pathname.startsWith(root.pathname)) return 'network';
	const rel = url.pathname.slice(root.pathname.length);
	const segments = rel.split('/');
	if (SERVER_PATHS.includes(segments[0].toLowerCase())) return 'network';
	if (shell.has(rel)) return 'shell';
	if (later.has(rel)) return 'later';
	// A page's address has no file extension; a file being opened or
	// downloaded does, and is the server's to answer.
	if (request.mode === 'navigate' && !segments[segments.length - 1].includes('.')) return 'page';
	return 'network';
}

/**
 * Whether an answer to opening a page means the server is down: what a reverse
 * proxy in front of Rollcall sends while Rollcall itself is stopped or
 * restarting.
 */
export function serverDown(status: number): boolean {
	return status === 502 || status === 503 || status === 504;
}
