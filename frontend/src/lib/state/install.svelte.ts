// Rollcall as an installed app: whether this browser can install it (for the
// hint on Settings › Appearance) and whether a newer version has been deployed
// (for the notice with a Reload button). The service worker itself is
// src/service-worker/index.ts; SvelteKit registers it.

import { updated } from '$app/state';
import { isChunkLoadError } from '#lib/util/chunkError.ts';
import { installHint, type InstallHint } from '#lib/util/install.ts';

/** Chrome's and Edge's "this can be installed" event, kept for the button. */
type InstallPrompt = Event & {
	prompt: () => Promise<unknown>;
	userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>;
};

let prompt: InstallPrompt | null = null;
let waiting: ServiceWorker | null = null;

export const install = $state<{ hint: InstallHint; updateReady: boolean; partFailed: boolean }>({
	hint: 'none',
	updateReady: false,
	// A part of the app loaded on first use couldn't be fetched, which after
	// an update means this page is an older version: the notice says so.
	partFailed: false
});

/**
 * A part of the app loaded on first use (a dialog, a settings section, the
 * 3D viewer) couldn't be fetched. The server has almost always been updated
 * since this page loaded, and the old version's files are gone: say so and
 * offer a reload.
 */
export function partFailed() {
	install.partFailed = true;
	install.updateReady = true;
}

function standalone(): boolean {
	return (
		(typeof matchMedia === 'function' && matchMedia('(display-mode: standalone)').matches) ||
		(navigator as Navigator & { standalone?: boolean }).standalone === true
	);
}

function refreshHint(installed = false) {
	install.hint = installHint({
		secure: window.isSecureContext,
		worker: 'serviceWorker' in navigator,
		standalone: installed || standalone(),
		prompt: prompt !== null,
		userAgent: navigator.userAgent,
		touchPoints: navigator.maxTouchPoints
	});
}

/** Shows the browser's own install dialog. True when it was accepted. */
export async function installApp(): Promise<boolean> {
	const ask = prompt;
	if (!ask) return false;
	// The browser allows one use of the event.
	prompt = null;
	await ask.prompt();
	const { outcome } = await ask.userChoice;
	refreshHint(outcome === 'accepted');
	return outcome === 'accepted';
}

/**
 * A worker with a newer build is ready. If this page is already that build
 * (it was loaded after the server was updated), the worker takes over quietly;
 * if the page is older, the notice offers a reload.
 */
async function onWaiting(worker: ServiceWorker) {
	waiting = worker;
	let stale = updated.current;
	try {
		stale = await updated.check();
	} catch {
		// Can't tell: go by what's known.
	}
	if (stale) install.updateReady = true;
	else worker.postMessage('skip-waiting');
}

/** Reloads into the new version, letting its worker take over first. */
export function reloadForUpdate() {
	const worker = waiting;
	if (!worker || !navigator.serviceWorker) {
		location.reload();
		return;
	}
	let done = false;
	const reload = () => {
		if (done) return;
		done = true;
		location.reload();
	};
	navigator.serviceWorker.addEventListener('controllerchange', reload, { once: true });
	// If the worker never answers, reload anyway: pages come from the network.
	setTimeout(reload, 3000);
	worker.postMessage('skip-waiting');
}

/** Starts listening, once, from the layout. Returns how to stop. */
export function watchInstall(): () => void {
	const onPrompt = (e: Event) => {
		prompt = e as InstallPrompt;
		refreshHint();
	};
	const onInstalled = () => {
		prompt = null;
		refreshHint(true);
	};
	// A part loaded on first use that failed somewhere without its own
	// handling: Vite's event for a part's files, or the rejection itself.
	const onPreloadError = () => partFailed();
	const onRejection = (e: PromiseRejectionEvent) => {
		if (isChunkLoadError(e.reason)) partFailed();
	};
	window.addEventListener('beforeinstallprompt', onPrompt);
	window.addEventListener('appinstalled', onInstalled);
	window.addEventListener('vite:preloadError', onPreloadError);
	window.addEventListener('unhandledrejection', onRejection);
	refreshHint();

	let stopped = false;
	if ('serviceWorker' in navigator) {
		// Resolves once this page has a worker; never, where there is none
		// (plain HTTP, or the development server).
		navigator.serviceWorker.ready.then((reg) => {
			if (stopped) return;
			const track = (worker: ServiceWorker | null) => {
				if (!worker) return;
				const check = () => {
					// "installed" with a worker already in charge means it waits.
					if (worker.state === 'installed' && navigator.serviceWorker.controller) {
						onWaiting(worker);
					}
				};
				worker.addEventListener('statechange', check);
				check();
			};
			track(reg.waiting);
			track(reg.installing);
			reg.addEventListener('updatefound', () => track(reg.installing));
		});
	}

	return () => {
		stopped = true;
		window.removeEventListener('beforeinstallprompt', onPrompt);
		window.removeEventListener('appinstalled', onInstalled);
		window.removeEventListener('vite:preloadError', onPreloadError);
		window.removeEventListener('unhandledrejection', onRejection);
	};
}

/** Asks the browser to look for a newer worker now, not at its next visit. */
export function refreshWorker() {
	navigator.serviceWorker
		?.getRegistration()
		.then((reg) => reg?.update())
		.catch(() => {
			// Offline, or no worker: the reload gets the new version anyway.
		});
}
