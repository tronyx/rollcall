import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$app/paths', () => ({ asset: (p: string) => p }));

/** The browser's event stream, with the test deciding what comes down it. */
class FakeStream {
	static all: FakeStream[] = [];
	static readonly CLOSED = 2;
	readyState = 0;
	closed = false;
	#heard = new Map<string, ((e: unknown) => void)[]>();

	constructor(readonly url: string) {
		FakeStream.all.push(this);
	}
	addEventListener(type: string, fn: (e: unknown) => void) {
		this.#heard.set(type, [...(this.#heard.get(type) ?? []), fn]);
	}
	close() {
		this.closed = true;
		this.readyState = FakeStream.CLOSED;
	}
	#say(type: string, e: unknown = {}) {
		for (const fn of this.#heard.get(type) ?? []) fn(e);
	}
	/** The connection is up. */
	opens() {
		this.readyState = 1;
		this.#say('open');
	}
	/** The server announces a change. */
	change(topic: string, client: string | null = 'another-tab') {
		this.#say('change', { data: JSON.stringify({ topic, client }) });
	}
	/** The connection drops; the browser is trying again by itself. */
	drops() {
		this.readyState = 0;
		this.#say('error');
	}
	/** The server answered with an error: the browser gives up. */
	refused() {
		this.readyState = FakeStream.CLOSED;
		this.#say('error');
	}
}

const newest = () => FakeStream.all.at(-1)!;

// The module keeps the one connection, so each test gets its own copy.
let live: typeof import('./live.ts');

beforeEach(async () => {
	vi.useFakeTimers();
	FakeStream.all = [];
	vi.stubGlobal('EventSource', FakeStream);
	vi.resetModules();
	live = await import('./live.ts');
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('live updates', () => {
	it('opens one connection for all listeners, and closes it with the last one', () => {
		const stopA = live.onLiveChange(['spools'], () => {});
		const stopB = live.onLiveChange(['prints'], () => {});
		expect(FakeStream.all).toHaveLength(1);
		expect(newest().url).toBe('/api/events');
		stopA();
		expect(newest().closed).toBe(false);
		stopB();
		expect(newest().closed).toBe(true);
		// And a new one for the next listener.
		live.onLiveChange(['spools'], () => {});
		expect(FakeStream.all).toHaveLength(2);
	});

	it('tells a listener the topics that changed, once for a burst', () => {
		const heard = vi.fn();
		live.onLiveChange(['spools', 'prints'], heard);
		newest().opens();
		newest().change('spools');
		vi.advanceTimersByTime(200);
		newest().change('prints');
		newest().change('locations');
		vi.advanceTimersByTime(299);
		expect(heard).not.toHaveBeenCalled();
		vi.advanceTimersByTime(1);
		expect(heard).toHaveBeenCalledExactlyOnceWith(new Set(['spools', 'prints']));
		// The next burst starts from nothing.
		newest().change('prints');
		vi.advanceTimersByTime(300);
		expect(heard).toHaveBeenLastCalledWith(new Set(['prints']));
	});

	it("leaves out this tab's own changes and other listeners' topics", async () => {
		const { CLIENT_ID } = await import('#lib/api/client.ts');
		const spools = vi.fn();
		const anything = vi.fn();
		live.onLiveChange(['spools'], spools);
		live.onLiveChange(null, anything);
		newest().opens();
		newest().change('spools', CLIENT_ID);
		newest().change('equipment');
		newest().change('not json at all');
		vi.advanceTimersByTime(300);
		expect(spools).not.toHaveBeenCalled();
		expect(anything).toHaveBeenCalledExactlyOnceWith(new Set(['equipment', 'not json at all']));
	});

	it('says everything may have changed when the server missed some, whatever the topics', () => {
		const heard = vi.fn();
		live.onLiveChange(['spools'], heard);
		newest().opens();
		newest().change('*', null);
		vi.advanceTimersByTime(300);
		expect(heard).toHaveBeenCalledExactlyOnceWith(new Set([live.EVERYTHING]));
		expect(live.touches(heard.mock.calls[0][0], 'prints')).toBe(true);
	});

	it('reloads everything after a dropped connection comes back, but not on the first connect', () => {
		const heard = vi.fn();
		live.onLiveChange(['spools'], heard);
		newest().opens();
		vi.advanceTimersByTime(300);
		expect(heard).not.toHaveBeenCalled();

		// The browser retries a dropped stream itself: same connection.
		newest().drops();
		expect(FakeStream.all).toHaveLength(1);
		newest().opens();
		vi.advanceTimersByTime(300);
		expect(heard).toHaveBeenCalledExactlyOnceWith(new Set([live.EVERYTHING]));
	});

	it('connects again by itself after the browser gave up, waiting longer each time', () => {
		const heard = vi.fn();
		live.onLiveChange(['spools'], heard);
		newest().opens();

		newest().refused();
		vi.advanceTimersByTime(4_999);
		expect(FakeStream.all).toHaveLength(1);
		vi.advanceTimersByTime(1);
		expect(FakeStream.all).toHaveLength(2);

		// Still refused: 10 s, then 20 s.
		newest().refused();
		vi.advanceTimersByTime(9_999);
		expect(FakeStream.all).toHaveLength(2);
		vi.advanceTimersByTime(1);
		expect(FakeStream.all).toHaveLength(3);
		newest().refused();
		vi.advanceTimersByTime(20_000);
		expect(FakeStream.all).toHaveLength(4);

		// Back: what was missed is read again, and the wait starts over.
		newest().opens();
		vi.advanceTimersByTime(300);
		expect(heard).toHaveBeenCalledExactlyOnceWith(new Set([live.EVERYTHING]));
		newest().refused();
		vi.advanceTimersByTime(5_000);
		expect(FakeStream.all).toHaveLength(5);
	});

	it('never waits more than a minute between tries', () => {
		live.onLiveChange(['spools'], () => {});
		for (let i = 0; i < 8; i++) {
			newest().refused();
			vi.advanceTimersByTime(60_000);
		}
		expect(FakeStream.all).toHaveLength(9);
	});

	it('does not connect again once nobody listens', () => {
		const stop = live.onLiveChange(['spools'], () => {});
		newest().refused();
		stop();
		vi.advanceTimersByTime(120_000);
		expect(FakeStream.all).toHaveLength(1);
	});

	it('does not call a listener that stopped while its burst was waiting', () => {
		const heard = vi.fn();
		const stop = live.onLiveChange(['spools'], heard);
		live.onLiveChange(['prints'], () => {});
		newest().opens();
		newest().change('spools');
		stop();
		vi.advanceTimersByTime(1_000);
		expect(heard).not.toHaveBeenCalled();
	});

	it('does nothing where there is no event stream', () => {
		vi.stubGlobal('EventSource', undefined);
		const stop = live.onLiveChange(['spools'], () => {});
		expect(FakeStream.all).toHaveLength(0);
		stop();
	});
});

describe('touches', () => {
	it('is true for a named topic, and for everything', () => {
		expect(live.touches(new Set(['spools']), 'spools', 'prints')).toBe(true);
		expect(live.touches(new Set(['brands']), 'spools', 'prints')).toBe(false);
		expect(live.touches(new Set([live.EVERYTHING]), 'spools')).toBe(true);
		expect(live.touches(new Set(), 'spools')).toBe(false);
	});
});

describe('the connection status', () => {
	it('says connecting, then connected, reconnecting when it drops and connected again', () => {
		const seen: string[] = [];
		const stopStatus = live.onLiveStatus((s) => seen.push(s));
		const stop = live.onLiveChange(['spools'], () => {});
		newest().opens();
		newest().drops();
		newest().opens();
		expect(seen).toEqual(['connecting', 'connected', 'reconnecting', 'connected']);
		stop();
		stopStatus();
	});

	it('tells a new listener the status at once, and stops telling it when asked', () => {
		const stop = live.onLiveChange(['spools'], () => {});
		newest().opens();
		const seen: string[] = [];
		const stopStatus = live.onLiveStatus((s) => seen.push(s));
		stopStatus();
		newest().drops();
		expect(seen).toEqual(['connected']);
		stop();
	});

	it('says reconnecting when the server refuses, until it is tried again', () => {
		const seen: string[] = [];
		const stopStatus = live.onLiveStatus((s) => seen.push(s));
		const stop = live.onLiveChange(['spools'], () => {});
		newest().refused();
		expect(seen.at(-1)).toBe('reconnecting');
		stop();
		stopStatus();
	});

	it('says connecting again once the last listener stops and a new one starts', () => {
		const seen: string[] = [];
		const stopStatus = live.onLiveStatus((s) => seen.push(s));
		const stop = live.onLiveChange(['spools'], () => {});
		newest().opens();
		stop();
		expect(seen.at(-1)).toBe('connecting');
		stopStatus();
	});
});
