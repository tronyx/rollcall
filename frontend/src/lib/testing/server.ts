// Stands in for the Rollcall server in tests: `fetch` is answered from a
// function, and every request is kept to look at afterwards.
import { vi } from 'vitest';

export interface Asked {
	method: string;
	/** The path under `/api`, with its query: `/spools?limit=60`. */
	path: string;
	body: unknown;
}

export interface Reply {
	status?: number;
	body?: unknown;
	headers?: Record<string, string>;
}

/** The server's shape for an error. */
export function refusal(status: number, code: string, message: string): Reply {
	return { status, body: { error: { code, message } } };
}

/**
 * Answers every request with what `answer` gives for it: a `Reply`, or
 * anything else as a 200 with that as its JSON. Returns what was asked.
 */
export function fakeServer(answer: (asked: Asked) => unknown): Asked[] {
	const asked: Asked[] = [];
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string | URL, init?: RequestInit) => {
			const u = new URL(String(url), 'http://rollcall.test');
			const body = typeof init?.body === 'string' ? JSON.parse(init.body) : (init?.body ?? null);
			const one: Asked = {
				method: init?.method ?? 'GET',
				path: u.pathname.replace(/^\/api/, '') + u.search,
				body
			};
			asked.push(one);
			const got = await answer(one);
			const reply: Reply =
				got !== null && typeof got === 'object' && ('status' in got || 'headers' in got)
					? (got as Reply)
					: { body: got };
			const status = reply.status ?? 200;
			return new Response(status === 204 ? null : JSON.stringify(reply.body ?? null), {
				status,
				headers: { 'content-type': 'application/json', ...reply.headers }
			});
		})
	);
	return asked;
}
