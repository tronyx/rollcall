// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { slowRequests, type SlowRequests } from '#lib/api/client.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ asset: (p: string) => p, resolve: (p: string) => p }));

const { serverNow, syncServerClock, useServerClock, resetServerClock } =
	await import('./serverClock.ts');

// The device's clock, which these tests hold still.
const LOCAL = Date.parse('2026-12-24T12:00:00.000Z');
const FIVE_MIN = 5 * 60_000;

/**
 * Each sample's round trip, in turn: performance.now() reads 0 when a
 * request goes out and the round trip when its answer is in.
 */
function roundTrips(...ms: number[]) {
	const reads = ms.flatMap((rtt) => [0, rtt]);
	vi.spyOn(performance, 'now').mockImplementation(() => reads.shift() ?? 0);
}

/** A server whose answers, in turn, say these times. */
function serverSays(...times: (number | null)[]) {
	return fakeServer(({ path }) => {
		if (path !== '/time') return [];
		const t = times.shift();
		return t == null ? refusal(500, 'internal', 'No.') : { now: new Date(t).toISOString() };
	});
}

beforeEach(() => {
	resetServerClock();
	vi.spyOn(Date, 'now').mockReturnValue(LOCAL);
});

afterEach(() => {
	// Back to jsdom's own answer.
	delete (document as { visibilityState?: string }).visibilityState;
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
	vi.useRealTimers();
});

describe('serverNow', () => {
	it("is the device's time until a sync", () => {
		expect(serverNow().getTime()).toBe(LOCAL);
	});

	it('follows a server 5 minutes ahead, with half the round trip added', async () => {
		roundTrips(200, 200, 200);
		serverSays(LOCAL + FIVE_MIN, LOCAL + FIVE_MIN, LOCAL + FIVE_MIN);
		await syncServerClock();
		// The answer left the server half a round trip (100 ms) before it came in.
		expect(serverNow().getTime()).toBe(LOCAL + FIVE_MIN + 100);
	});

	it('goes by the sample with the shortest round trip', async () => {
		roundTrips(400, 100, 300);
		serverSays(LOCAL + FIVE_MIN, LOCAL + FIVE_MIN, LOCAL + FIVE_MIN);
		await syncServerClock();
		expect(serverNow().getTime()).toBe(LOCAL + FIVE_MIN + 50);
	});

	it('keeps the last offset when a sync fails, and says nothing', async () => {
		roundTrips(200, 200, 200);
		serverSays(LOCAL + FIVE_MIN, LOCAL + FIVE_MIN, LOCAL + FIVE_MIN);
		await syncServerClock();
		roundTrips(200, 200, 200);
		serverSays(null, null, null);
		await expect(syncServerClock()).resolves.toBe(false);
		expect(serverNow().getTime()).toBe(LOCAL + FIVE_MIN + 100);
		// An answer that isn't a time is no better.
		fakeServer(() => ({ when: 'now' }));
		await syncServerClock();
		expect(serverNow().getTime()).toBe(LOCAL + FIVE_MIN + 100);
	});

	it('uses the samples that came back when a later one fails', async () => {
		// A failed sample reads the clock only as it goes out.
		const reads = [0, 300, 0, 0, 100];
		vi.spyOn(performance, 'now').mockImplementation(() => reads.shift() ?? 0);
		serverSays(LOCAL - FIVE_MIN, null, LOCAL - FIVE_MIN);
		await expect(syncServerClock()).resolves.toBe(true);
		expect(serverNow().getTime()).toBe(LOCAL - FIVE_MIN + 50);
	});

	it('gives up after the first try when the server is out of reach', async () => {
		const asked = serverSays(null, null, null);
		await expect(syncServerClock()).resolves.toBe(false);
		expect(asked.filter((a) => a.path === '/time')).toHaveLength(1);
	});

	it('shares one sync between callers that ask at once', async () => {
		roundTrips(200, 200, 200);
		const asked = serverSays(LOCAL + FIVE_MIN, LOCAL + FIVE_MIN, LOCAL + FIVE_MIN);
		await Promise.all([syncServerClock(), syncServerClock()]);
		expect(asked.filter((a) => a.path === '/time')).toHaveLength(3);
		expect(serverNow().getTime()).toBe(LOCAL + FIVE_MIN + 100);
	});

	it('gives up on a hung answer before it shows as slow on the page', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'setTimeout', 'clearTimeout'] });
		// A server that never answers, until the request is given up on.
		vi.stubGlobal(
			'fetch',
			vi.fn(
				(_url: string, init?: RequestInit) =>
					new Promise((_resolve, reject) =>
						init?.signal?.addEventListener('abort', () =>
							reject(new DOMException('Aborted', 'AbortError'))
						)
					)
			)
		);
		// The timer the client falls back on where AbortSignal.timeout is
		// missing, so the fake clock decides when it is given up on.
		const timeout = AbortSignal.timeout;
		Object.defineProperty(AbortSignal, 'timeout', { value: undefined, configurable: true });
		let worst = 0;
		const stop = slowRequests.subscribe((s: SlowRequests) => (worst = Math.max(worst, s.reads)));
		let done: boolean | null = null;
		syncServerClock().then((ok) => (done = ok));
		await vi.advanceTimersByTimeAsync(60_000);
		stop();
		Object.defineProperty(AbortSignal, 'timeout', { value: timeout, configurable: true });
		expect(done).toBe(false);
		expect(worst).toBe(0);
	});
});

describe('useServerClock', () => {
	it('syncs at once, every 10 minutes, and when the page is shown again, until stopped', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'setTimeout', 'clearTimeout'] });
		const asked = serverSays(...Array(30).fill(LOCAL + FIVE_MIN));
		const synced = vi.fn();
		const stop = useServerClock(synced);
		const syncs = () => asked.filter((a) => a.path === '/time').length;
		await vi.waitFor(() => expect(synced).toHaveBeenCalledTimes(1));
		const first = syncs();
		expect(first).toBeGreaterThan(0);

		await vi.advanceTimersByTimeAsync(10 * 60_000);
		await vi.waitFor(() => expect(synced).toHaveBeenCalledTimes(2));

		// Hidden: nothing to count down on screen.
		Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
		const hidden = syncs();
		document.dispatchEvent(new Event('visibilitychange'));
		await Promise.resolve();
		expect(syncs()).toBe(hidden);
		expect(synced).toHaveBeenCalledTimes(2);

		// Shown again after the tablet slept.
		Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
		document.dispatchEvent(new Event('visibilitychange'));
		await vi.waitFor(() => expect(synced).toHaveBeenCalledTimes(3));

		stop();
		const before = syncs();
		await vi.advanceTimersByTimeAsync(30 * 60_000);
		document.dispatchEvent(new Event('visibilitychange'));
		await Promise.resolve();
		expect(syncs()).toBe(before);
		expect(vi.getTimerCount()).toBe(0);
	});

	it('tries again soon after a sync that failed, and when the network is back', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'setTimeout', 'clearTimeout'] });
		// Out of reach at first (a tablet waking before its Wi-Fi), then fine.
		const asked = serverSays(null, ...Array(30).fill(LOCAL + FIVE_MIN));
		const syncs = () => asked.filter((a) => a.path === '/time').length;
		const synced = vi.fn();
		const stop = useServerClock(synced);
		await vi.waitFor(() => expect(syncs()).toBe(1));
		expect(serverNow().getTime()).toBe(LOCAL);
		// Half a minute later, not ten.
		await vi.advanceTimersByTimeAsync(30_000);
		await vi.waitFor(() => expect(synced).toHaveBeenCalledTimes(1));
		expect(serverNow().getTime()).toBeGreaterThan(LOCAL + FIVE_MIN - 1000);

		const before = syncs();
		window.dispatchEvent(new Event('online'));
		await vi.waitFor(() => expect(syncs()).toBe(before + 3));
		stop();
		const after = syncs();
		window.dispatchEvent(new Event('online'));
		await vi.advanceTimersByTimeAsync(60_000);
		expect(syncs()).toBe(after);
		expect(vi.getTimerCount()).toBe(0);
	});

	it('stops trying again while the page is hidden, and syncs when it is shown', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'setTimeout', 'clearTimeout'] });
		const asked = serverSays(null, null, null, ...Array(30).fill(LOCAL + FIVE_MIN));
		const syncs = () => asked.filter((a) => a.path === '/time').length;
		const synced = vi.fn();
		Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
		const stop = useServerClock(synced);
		await vi.waitFor(() => expect(syncs()).toBe(1));
		// Hidden: no retry every 20 s.
		await vi.advanceTimersByTimeAsync(5 * 60_000);
		expect(syncs()).toBe(1);
		Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
		document.dispatchEvent(new Event('visibilitychange'));
		await vi.waitFor(() => expect(syncs()).toBe(2));
		stop();
	});

	it("syncs again when the device's clock is changed while the page is open", async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'setTimeout', 'clearTimeout'] });
		let local = LOCAL;
		let mono = 0;
		vi.spyOn(Date, 'now').mockImplementation(() => local);
		vi.spyOn(performance, 'now').mockImplementation(() => mono);
		const asked = serverSays(...Array(30).fill(LOCAL + FIVE_MIN));
		const syncs = () => asked.filter((a) => a.path === '/time').length;
		const stop = useServerClock();
		await vi.waitFor(() => expect(syncs()).toBe(3));
		// Both clocks move together: nothing to do.
		local += 30_000;
		mono += 30_000;
		await vi.advanceTimersByTimeAsync(30_000);
		expect(syncs()).toBe(3);
		// The device's clock is put an hour forward.
		local += 30_000 + 60 * 60_000;
		mono += 30_000;
		await vi.advanceTimersByTimeAsync(30_000);
		await vi.waitFor(() => expect(syncs()).toBe(6));
		stop();
	});
});
