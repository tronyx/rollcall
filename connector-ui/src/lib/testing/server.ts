// Stands in for the connector in tests: `fetch` is answered from a function,
// and every request is kept to look at afterwards.
import { vi } from 'vitest';
import type { ConnectorState } from '../api.ts';

export interface Asked {
	method: string;
	/** The path, such as `/api/state`. */
	path: string;
	body: unknown;
	headers: Record<string, string>;
}

/** Marks a `Reply`, so a body with a `status` of its own isn't taken for one. */
const REPLY = Symbol('reply');

export interface Reply {
	[REPLY]: true;
	status?: number;
	body?: unknown;
	headers?: Record<string, string>;
}

/** The connector's shape for an error. */
export function refusal(
	status: number,
	code: string,
	message: string,
	headers?: Record<string, string>
): Reply {
	return reply(status, { error: { code, message } }, headers);
}

/** An answer with this status, body and headers. */
export function reply(status: number, body?: unknown, headers?: Record<string, string>): Reply {
	return { [REPLY]: true, status, body, headers };
}

/** A 204, as the connector answers a change. */
export const done: Reply = reply(204);

/**
 * Answers every request with what `answer` gives for it: a `Reply` (from
 * `reply`, `refusal` or `done`), or anything else as a 200 with that as its
 * JSON. Returns what was asked.
 */
export function fakeServer(answer: (asked: Asked) => unknown): Asked[] {
	const asked: Asked[] = [];
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string | URL, init?: RequestInit) => {
			const u = new URL(String(url), 'https://connector.test');
			const body = typeof init?.body === 'string' ? JSON.parse(init.body) : null;
			const headers: Record<string, string> = {};
			new Headers(init?.headers).forEach((v, k) => (headers[k] = v));
			const one: Asked = { method: init?.method ?? 'GET', path: u.pathname, body, headers };
			asked.push(one);
			const got = await answer(one);
			const given: Reply =
				got !== null && typeof got === 'object' && REPLY in got ? (got as Reply) : reply(200, got);
			const status = given.status ?? 200;
			return new Response(status === 204 ? null : JSON.stringify(given.body ?? null), {
				status,
				headers: { 'content-type': 'application/json', ...given.headers }
			});
		})
	);
	return asked;
}

/** A connector's state, as `/api/state` gives it, with `over` on top. */
export function makeState(over: Partial<ConnectorState> = {}): ConnectorState {
	return {
		name: 'garage-connector',
		address: 'https://rollcall.example.com',
		status: { state: 'connected', since: '2026-12-27T09:30:00Z' },
		list: [],
		suggestions: [],
		trust: false,
		version: '0.9.3',
		slices: null,
		...over
	};
}

/** The requests that changed something, as `METHOD /path`. */
export function writes(asked: Asked[]): string[] {
	return asked.filter((a) => a.method !== 'GET').map((a) => `${a.method} ${a.path}`);
}
