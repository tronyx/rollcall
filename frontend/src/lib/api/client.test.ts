import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$app/paths', () => ({ asset: (p: string) => p }));

import {
	api,
	ApiError,
	handleSaved,
	handleSignedOut,
	handleViewOnly,
	isAborted,
	latestOnly,
	retrySlow,
	SLOW_AFTER_MS,
	slowRequests,
	stopWaiting,
	SUPERSEDED,
	TIMEOUT_MS,
	type SlowRequests
} from './client.ts';

type Reply = { status?: number; body?: string; headers?: Record<string, string> };

/** A fetch that answers with `reply` at once. */
function answering(reply: Reply | (() => Reply)) {
	return vi.fn(async () => {
		const r = typeof reply === 'function' ? reply() : reply;
		const status = r.status ?? 200;
		return new Response(status === 204 ? null : (r.body ?? ''), { status, headers: r.headers });
	});
}

/** A fetch that never answers, until its signal aborts. */
function hanging() {
	return vi.fn(
		(_url: string, init?: RequestInit) =>
			new Promise<Response>((_, reject) => {
				init?.signal?.addEventListener('abort', () =>
					reject(new DOMException('aborted', 'AbortError'))
				);
			})
	);
}

const json = (v: unknown, status = 200): Reply => ({ status, body: JSON.stringify(v) });

async function failure(p: Promise<unknown>): Promise<ApiError> {
	try {
		await p;
	} catch (e) {
		if (e instanceof ApiError) return e;
		throw e;
	}
	throw new Error('expected the request to fail');
}

let timeoutSignal: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
	vi.useFakeTimers();
	// The browser's own timeout signal, driven by the test's clock.
	timeoutSignal = vi.spyOn(AbortSignal, 'timeout').mockImplementation((ms: number) => {
		const c = new AbortController();
		setTimeout(() => c.abort(), ms);
		return c.signal;
	});
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	handleSignedOut(() => {});
});

describe('request', () => {
	it('sends JSON with the tab id and returns the answer', async () => {
		const fetch = answering(json({ id: 's1' }));
		vi.stubGlobal('fetch', fetch);
		const spool = await api.updateSpool('s1', { notes: 'x' } as never);
		expect(spool).toEqual({ id: 's1' });
		const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit];
		expect(url).toBe('/api/spools/s1');
		expect(init.method).toBe('PUT');
		expect(init.body).toBe('{"notes":"x"}');
		const headers = init.headers as Record<string, string>;
		expect(headers['content-type']).toBe('application/json');
		expect(headers['x-rollcall-client']).toMatch(/^[0-9a-f]+$/);
		expect(init.signal).toBeInstanceOf(AbortSignal);
	});

	it('answers undefined for 204 and for an empty 200', async () => {
		vi.stubGlobal('fetch', answering({ status: 204 }));
		expect(await api.deleteSpool('s1')).toBeUndefined();
		vi.stubGlobal('fetch', answering({ status: 200, body: '' }));
		expect(await api.logout()).toBeUndefined();
	});

	it("shows the server's own words for a 4xx, and keeps the rest of the body", async () => {
		vi.stubGlobal(
			'fetch',
			answering(
				json(
					{ error: { code: 'would_empty', message: 'Only 40 g is left.' }, remaining_g: 40 },
					409
				)
			)
		);
		const e = await failure(api.adjustWeight('s1', { kind: 'print', delta_g: -50 }));
		expect(e.status).toBe(409);
		expect(e.code).toBe('would_empty');
		expect(e.message).toBe('Only 40 g is left.');
		expect(e.data?.remaining_g).toBe(40);
	});

	it('hides a 5xx page behind a plain line', async () => {
		vi.stubGlobal('fetch', answering({ status: 502, body: '<html>Bad Gateway</html>' }));
		const e = await failure(api.stats());
		expect(e.status).toBe(502);
		expect(e.code).toBe('unknown');
		expect(e.message).toMatch(/Something went wrong on the Rollcall server/);
	});

	it('treats a 200 that is not JSON as an error, not as data', async () => {
		vi.stubGlobal(
			'fetch',
			answering({ status: 200, body: '<!doctype html><title>Sign in to continue</title>' })
		);
		const e = await failure(api.spools());
		expect(e.code).toBe('bad_response');
		expect(e.status).toBe(200);
		expect(e.message).toMatch(/didn't come from Rollcall/);
	});

	it('says so when the server cannot be reached', async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => {
				throw new TypeError('Failed to fetch');
			})
		);
		const e = await failure(api.spools());
		expect(e.code).toBe('network');
		expect(e.status).toBe(0);
	});

	it('calls the signed-out handler on a 401, except while signing in', async () => {
		const out = vi.fn();
		handleSignedOut(out);
		vi.stubGlobal(
			'fetch',
			answering(json({ error: { code: 'unauthorized', message: 'no' } }, 401))
		);
		await failure(api.spools());
		expect(out).toHaveBeenCalledTimes(1);
		await failure(api.login({ username: 'a', password: 'b' }));
		expect(out).toHaveBeenCalledTimes(1);
	});

	it('tells the view-only handler when a change is refused for that, and for nothing else', async () => {
		const told = vi.fn();
		handleViewOnly(told);
		const refused = (code: string, message: string) =>
			vi.stubGlobal('fetch', answering(json({ error: { code, message } }, 403)));
		refused('view_only', "This account is view only, so it can't change anything.");
		const e = await failure(api.deleteToken('abc'));
		expect(told).toHaveBeenCalledTimes(1);
		// The page that asked still gets the error, in the server's plain words.
		expect(e.status).toBe(403);
		expect(e.code).toBe('view_only');
		expect(e.message).toMatch(/view only/);
		// Another 403 is the page's own to show.
		refused('forbidden', 'Only an admin can do that.');
		await failure(api.users());
		refused('token_scope', 'This API token is read-only.');
		await failure(api.users());
		expect(told).toHaveBeenCalledTimes(1);
		handleViewOnly(() => {});
	});
});

describe('what this tab saves', () => {
	afterEach(() => handleSaved(() => {}));

	it('is told with its topic and path, once the server has taken it', async () => {
		const saved = vi.fn();
		handleSaved(saved);
		vi.stubGlobal('fetch', answering(json({ spool: {}, event: {} })));
		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 });
		expect(saved).toHaveBeenCalledExactlyOnceWith('spools', '/spools/abc/weight');
		// An answer without a body counts the same.
		vi.stubGlobal('fetch', answering({ status: 204 }));
		await api.deleteToken('t1');
		expect(saved).toHaveBeenLastCalledWith('account', '/account/tokens/t1');
		expect(saved).toHaveBeenCalledTimes(2);
	});

	it('is not told of a read, or of a change the server refused', async () => {
		const saved = vi.fn();
		handleSaved(saved);
		vi.stubGlobal('fetch', answering(json([])));
		await api.users();
		vi.stubGlobal('fetch', answering(json({ error: { code: 'conflict', message: 'No.' } }, 409)));
		await failure(api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }));
		vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
		await failure(api.deleteToken('t1'));
		expect(saved).not.toHaveBeenCalled();
	});
});

describe('timeouts', () => {
	it('gives up on an answer whose body stalls halfway', async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async (_url: string, init?: RequestInit) => {
				const body = new ReadableStream<Uint8Array>({
					start(c) {
						c.enqueue(new TextEncoder().encode('{"id":'));
						init?.signal?.addEventListener('abort', () =>
							c.error(new DOMException('aborted', 'AbortError'))
						);
					}
				});
				return new Response(body, { status: 200 });
			})
		);
		const p = failure(api.stats());
		await vi.advanceTimersByTimeAsync(TIMEOUT_MS);
		const e = await p;
		expect(e.code).toBe('timeout');
		expect(e.message).toMatch(/didn't answer in time/);
	});

	it('gives up on a request that hangs, so nothing waits for ever', async () => {
		const fetch = hanging();
		vi.stubGlobal('fetch', fetch);
		const p = failure(api.adjustWeight('s1', { kind: 'quick_adjust', delta_g: -10 }));
		await vi.advanceTimersByTimeAsync(TIMEOUT_MS - 1);
		const signal = (fetch.mock.calls[0][1] as RequestInit).signal!;
		expect(signal.aborted).toBe(false);
		await vi.advanceTimersByTimeAsync(1);
		const e = await p;
		expect(signal.aborted).toBe(true);
		expect(e.code).toBe('timeout');
		expect(e.message).toMatch(/didn't answer in time/);
	});

	it('uses the browser timeout signal where there is one, and a timer where there is not', async () => {
		vi.stubGlobal('fetch', hanging());
		const p = failure(api.stats());
		expect(timeoutSignal).toHaveBeenCalledWith(TIMEOUT_MS);
		await vi.advanceTimersByTimeAsync(TIMEOUT_MS);
		expect((await p).code).toBe('timeout');

		// An older browser.
		const real = Object.getOwnPropertyDescriptor(AbortSignal, 'timeout')!;
		Object.defineProperty(AbortSignal, 'timeout', { value: undefined, configurable: true });
		try {
			const q = failure(api.stats());
			await vi.advanceTimersByTimeAsync(TIMEOUT_MS);
			expect((await q).code).toBe('timeout');
		} finally {
			Object.defineProperty(AbortSignal, 'timeout', real);
		}
	});

	it('gives slow work and uploads longer', async () => {
		vi.stubGlobal('fetch', hanging());
		let done = false;
		const p = failure(api.parseUrl('https://example.com/pla')).finally(() => (done = true));
		await vi.advanceTimersByTimeAsync(TIMEOUT_MS * 2);
		expect(done).toBe(false);
		await vi.advanceTimersByTimeAsync(120_000);
		expect((await p).code).toBe('timeout');

		done = false;
		const up = failure(api.importSpools(new Blob(['a,b']))).finally(() => (done = true));
		await vi.advanceTimersByTimeAsync(10 * 60_000);
		expect(done).toBe(false);
		await vi.advanceTimersByTimeAsync(6 * 60_000);
		expect((await up).code).toBe('timeout');
	});
});

describe('cancelling', () => {
	it('aborts with the caller signal, as a failure that is nothing to show', async () => {
		const fetch = hanging();
		vi.stubGlobal('fetch', fetch);
		const controller = new AbortController();
		const p = failure(api.spools({ q: 'red' }, { signal: controller.signal }));
		await vi.advanceTimersByTimeAsync(10);
		controller.abort();
		const e = await p;
		expect(e.code).toBe('aborted');
		expect(isAborted(e)).toBe(true);
		expect((fetch.mock.calls[0][1] as RequestInit).signal!.aborted).toBe(true);
		expect(isAborted(new ApiError(0, 'timeout', 'x'))).toBe(false);
	});

	it('does not start a request whose signal is already aborted', async () => {
		const fetch = hanging();
		vi.stubGlobal('fetch', fetch);
		const e = await failure(api.spools({}, { signal: AbortSignal.abort() }));
		expect(e.code).toBe('aborted');
		expect(fetch).not.toHaveBeenCalled();
	});
});

describe('latestOnly', () => {
	/** A fetch whose answers are released by hand, in any order. */
	function manual() {
		const waiting: { url: string; signal: AbortSignal; answer: (v: unknown) => void }[] = [];
		const fetch = vi.fn(
			(url: string, init?: RequestInit) =>
				new Promise<Response>((resolve, reject) => {
					const signal = init!.signal!;
					signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
					waiting.push({
						url,
						signal,
						answer: (v) => resolve(new Response(JSON.stringify(v), { status: 200 }))
					});
				})
		);
		return { fetch, waiting };
	}

	it('aborts the search before it and drops its answer', async () => {
		const { fetch, waiting } = manual();
		vi.stubGlobal('fetch', fetch);
		const newest = latestOnly();
		const first = newest((signal) => api.spools({ q: 'r' }, { signal }));
		await vi.advanceTimersByTimeAsync(1);
		const second = newest((signal) => api.spools({ q: 'red' }, { signal }));
		await vi.advanceTimersByTimeAsync(1);
		expect(waiting[0].signal.aborted).toBe(true);
		expect(waiting[1].signal.aborted).toBe(false);
		expect(await first).toBe(SUPERSEDED);
		waiting[1].answer([{ id: 'red' }]);
		expect(await second).toEqual([{ id: 'red' }]);
	});

	it('drops an older answer that arrives after a newer call, even if it could not be aborted', async () => {
		const newest = latestOnly();
		let releaseOld!: (v: string) => void;
		const old = newest(() => new Promise<string>((r) => (releaseOld = r)));
		const fresh = newest(async () => 'new');
		releaseOld('old');
		expect(await old).toBe(SUPERSEDED);
		expect(await fresh).toBe('new');
	});

	it("throws the newest call's own failure", async () => {
		vi.stubGlobal(
			'fetch',
			answering(json({ error: { code: 'bad_request', message: 'No.' } }, 400))
		);
		const newest = latestOnly();
		const e = await failure(newest((signal) => api.spools({}, { signal })) as Promise<unknown>);
		expect(e.message).toBe('No.');
	});
});

describe('slow requests', () => {
	let seen: SlowRequests;
	let stop: () => void;
	beforeEach(() => {
		stop = slowRequests.subscribe((s) => (seen = s));
	});
	afterEach(() => stop());

	it('counts a read as slow after a while, and no longer once it answers or fails', async () => {
		vi.stubGlobal('fetch', hanging());
		expect(seen).toEqual({ reads: 0, writes: 0 });
		const p = failure(api.spools());
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS - 1);
		expect(seen).toEqual({ reads: 0, writes: 0 });
		await vi.advanceTimersByTimeAsync(1);
		expect(seen).toEqual({ reads: 1, writes: 0 });
		await vi.advanceTimersByTimeAsync(TIMEOUT_MS);
		await p;
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('waits as long as a request says before counting it as slow', async () => {
		vi.stubGlobal('fetch', hanging());
		// Listening for printers takes 6 seconds by itself: that isn't slow.
		const listen = failure(api.findPrinters());
		await vi.advanceTimersByTimeAsync(10_000 - 1);
		expect(seen).toEqual({ reads: 0, writes: 0 });
		await vi.advanceTimersByTimeAsync(1);
		expect(seen.reads).toBe(1);
		stopWaiting();
		await listen;
		expect(seen).toEqual({ reads: 0, writes: 0 });

		// A scan can take 20 seconds.
		const scan = failure(api.scanForPrinters({ range: '192.168.1.0/24' }));
		await vi.advanceTimersByTimeAsync(25_000 - 1);
		expect(seen).toEqual({ reads: 0, writes: 0 });
		await vi.advanceTimersByTimeAsync(1);
		expect(seen.writes).toBe(1);
		stopWaiting();
		await scan;
	});

	it('is not slow when the answer comes quickly', async () => {
		vi.stubGlobal('fetch', answering(json([])));
		await api.spools();
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS * 2);
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('starts a slow read again on Retry, and the caller gets the new answer', async () => {
		let calls = 0;
		const fetch = vi.fn((_url: string, init?: RequestInit) => {
			calls += 1;
			if (calls > 1) return Promise.resolve(new Response('[{"id":"s1"}]', { status: 200 }));
			return new Promise<Response>((_, reject) => {
				init?.signal?.addEventListener('abort', () =>
					reject(new DOMException('aborted', 'AbortError'))
				);
			});
		});
		vi.stubGlobal('fetch', fetch);
		const p = api.spools();
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
		expect(seen.reads).toBe(1);
		retrySlow();
		expect(await p).toEqual([{ id: 's1' }]);
		expect(fetch).toHaveBeenCalledTimes(2);
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('says what an AI request waits on, but not while another request is slow too', async () => {
		vi.stubGlobal('fetch', hanging());
		const ai = failure(api.testAi());
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
		expect(seen.writes).toBe(1);
		expect(seen.waitingFor).toMatch(/AI model/);
		const read = failure(api.spools());
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
		expect(seen).toEqual({ reads: 1, writes: 1 });
		stopWaiting();
		await Promise.all([ai, read]);
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('says reading a label is still going without blaming the AI model', async () => {
		vi.stubGlobal('fetch', hanging());
		const label = failure(api.readLabel([]));
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
		expect(seen.writes).toBe(1);
		expect(seen.waitingFor).toMatch(/^Still reading the label/);
		expect(seen.waitingFor).not.toMatch(/AI/);
		stopWaiting();
		await label;
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('never sends a change twice: Retry leaves it, Stop waiting fails it', async () => {
		const fetch = hanging();
		vi.stubGlobal('fetch', fetch);
		const p = failure(api.adjustWeight('s1', { kind: 'quick_adjust', delta_g: -10 }));
		await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
		expect(seen).toEqual({ reads: 0, writes: 1 });
		retrySlow();
		await vi.advanceTimersByTimeAsync(1);
		expect(fetch).toHaveBeenCalledTimes(1);
		expect(seen.writes).toBe(1);
		stopWaiting();
		const e = await p;
		expect(e.code).toBe('timeout');
		expect(e.message).toMatch(/check whether it was saved/);
		expect(fetch).toHaveBeenCalledTimes(1);
		expect(seen).toEqual({ reads: 0, writes: 0 });
	});

	it('gives up on a read after a few retries', async () => {
		const fetch = hanging();
		vi.stubGlobal('fetch', fetch);
		const p = failure(api.spools());
		for (let i = 0; i < 3; i += 1) {
			await vi.advanceTimersByTimeAsync(SLOW_AFTER_MS);
			retrySlow();
			await vi.advanceTimersByTimeAsync(1);
		}
		const e = await p;
		expect(fetch).toHaveBeenCalledTimes(3);
		expect(e.code).toBe('timeout');
	});
});
