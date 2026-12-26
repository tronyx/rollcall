import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AuthStatus } from '#lib/api/types.ts';
import { makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import { askHosting, hosting, noteHosting } from './hosting.svelte.ts';

const status = (over: Partial<AuthStatus>): AuthStatus => ({
	setup_needed: false,
	setup_code_needed: false,
	registration_enabled: false,
	user: makeUser('member'),
	hosted: false,
	...over
});

afterEach(() => {
	vi.unstubAllGlobals();
	hosting.hosted = false;
	hosting.known = false;
});

describe('whether this Rollcall is hosted', () => {
	it('is not, until the server says so', () => {
		expect(hosting.hosted).toBe(false);
	});

	it('goes by what the server says with who is signed in', () => {
		noteHosting(status({ hosted: true }));
		expect(hosting.hosted).toBe(true);
		noteHosting(status({ hosted: false }));
		expect(hosting.hosted).toBe(false);
	});

	it('keeps what it knows when nobody is signed in: they are not told', () => {
		noteHosting(status({ hosted: true }));
		noteHosting(status({ user: null, hosted: null }));
		expect(hosting.hosted).toBe(true);
	});

	it('asks again after signing in', async () => {
		const asked = fakeServer(() => status({ hosted: true }));

		expect(await askHosting()).toBe('told');
		expect(hosting.hosted).toBe(true);
		expect(hosting.known).toBe(true);
		expect(asked.map((a) => `${a.method} ${a.path}`)).toEqual(['GET /auth/status']);
	});

	it('says when it could not find out', async () => {
		fakeServer(() => refusal(500, 'internal', 'Something went wrong.'));
		expect(await askHosting()).toBe('failed');
		expect(hosting.hosted).toBe(false);
		expect(hosting.known).toBe(false);

		// Or when the answer has nobody signed in, so it says nothing.
		fakeServer(() => status({ user: null, hosted: null }));
		expect(await askHosting()).toBe('signed-out');
		expect(hosting.known).toBe(false);
	});
});
