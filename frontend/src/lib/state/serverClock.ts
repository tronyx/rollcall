// The server's clock, for countdowns to times the server set (a dry's
// end), so a device whose own clock is off still counts right. The
// difference from the device's clock is measured against GET /api/time,
// allowing half the round trip for the answer to arrive. Until it is
// measured it is 0, the device's own time, and a failed measure keeps the
// last one.

import { api } from '#lib/api/client.ts';

/** How many requests a sync makes; the one that came back quickest wins. */
const SAMPLES = 3;
/** How often a page that counts down syncs again while it's open. */
const EVERY_MS = 10 * 60_000;
/** How soon a sync that failed is tried again (a tablet waking before its Wi-Fi). */
const RETRY_MS = 20_000;
/** How often the device's clock is checked for being changed. */
const CHECK_MS = 30_000;
/** How far the device's clock may move apart from the monotonic one before a sync. */
const JUMP_MS = 2_000;

/** Milliseconds the server's clock is ahead of the device's. */
let offset = 0;
/** The sync running now, which callers that ask meanwhile share. */
let running: Promise<boolean> | null = null;

/** The time now by the server's clock. */
export function serverNow(): Date {
	return new Date(Date.now() + offset);
}

/** One measure: the offset it gives and the round trip it took, or null. */
async function sample(): Promise<{ offset: number; rtt: number } | null> {
	try {
		const sent = performance.now();
		const { now } = await api.serverTime();
		const rtt = performance.now() - sent;
		const at = typeof now === 'string' ? Date.parse(now) : NaN;
		if (!Number.isFinite(at)) return null;
		return { offset: at + rtt / 2 - Date.now(), rtt };
	} catch {
		return null;
	}
}

async function measure(): Promise<boolean> {
	let best: { offset: number; rtt: number } | null = null;
	for (let i = 0; i < SAMPLES; i++) {
		const got = await sample();
		// The first failing means the server is out of reach: the others would too.
		if (!got && !best) return false;
		if (got && (!best || got.rtt < best.rtt)) best = got;
	}
	if (!best) return false;
	offset = Math.round(best.offset);
	return true;
}

/**
 * Measures the server's clock again, and says whether it could. Never
 * fails: a failure keeps the last offset. Callers that ask while one runs
 * share it.
 */
export function syncServerClock(): Promise<boolean> {
	running ??= measure().finally(() => (running = null));
	return running;
}

/**
 * For a page that counts down: syncs now, every 10 minutes, when the page
 * is shown again (a tablet that slept), when the network is back, when the
 * device's clock is changed, and every 20 seconds after a sync that failed
 * while the page is shown (until one works), calling
 * `onsync` after each that measured. Returns the function that stops it.
 */
export function useServerClock(onsync: () => void = () => {}): () => void {
	let stopped = false;
	let retry: ReturnType<typeof setTimeout> | undefined;
	const sync = () => {
		clearTimeout(retry);
		retry = undefined;
		return syncServerClock().then((ok) => {
			if (stopped) return;
			if (ok) onsync();
			// A hidden page waits: showing it again syncs anyway.
			else if (document.visibilityState !== 'hidden') retry ??= setTimeout(sync, RETRY_MS);
		});
	};
	const shown = () => {
		if (document.visibilityState === 'visible') sync();
	};
	// Date.now() and performance.now() move together unless the device's
	// clock is changed.
	let wall = Date.now();
	let mono = performance.now();
	const check = () => {
		const [w, m] = [Date.now(), performance.now()];
		const jumped = Math.abs(w - wall - (m - mono)) > JUMP_MS;
		[wall, mono] = [w, m];
		if (jumped) sync();
	};
	sync();
	const timer = setInterval(sync, EVERY_MS);
	const checker = setInterval(check, CHECK_MS);
	document.addEventListener('visibilitychange', shown);
	window.addEventListener('online', sync);
	return () => {
		stopped = true;
		clearInterval(timer);
		clearInterval(checker);
		clearTimeout(retry);
		document.removeEventListener('visibilitychange', shown);
		window.removeEventListener('online', sync);
	};
}

/** Back to the device's own clock, for tests. */
export function resetServerClock(): void {
	offset = 0;
	running = null;
}
