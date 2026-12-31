// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, ApiError, errorText, onSignedOut, waitText } from './api.ts';
import { done, fakeServer, refusal } from './testing/server.ts';

afterEach(() => {
	vi.unstubAllGlobals();
	onSignedOut(null);
});

describe('requests', () => {
	it('marks every write with X-Requested-With and sends JSON', async () => {
		const asked = fakeServer(() => done);
		await api.name('Garage');
		await api.remove('a1');
		await api.logout();
		expect(asked.map((a) => [a.method, a.path, a.headers['x-requested-with']])).toEqual([
			['PUT', '/api/name', 'rollcall-connector'],
			['DELETE', '/api/list/a1', 'rollcall-connector'],
			['POST', '/api/logout', 'rollcall-connector']
		]);
		expect(asked[0].headers['content-type']).toBe('application/json');
		expect(asked[0].body).toEqual({ name: 'Garage' });
	});

	it("gives the Rollcall Connector's error text, code and wait", async () => {
		fakeServer(() =>
			refusal(429, 'too_many_requests', 'Too many wrong tries. Try again in a few minutes.', {
				'retry-after': '540'
			})
		);
		const e = await api.login('wrong password').catch((e: unknown) => e);
		expect(e).toBeInstanceOf(ApiError);
		const err = e as ApiError;
		expect(err.status).toBe(429);
		expect(err.code).toBe('too_many_requests');
		expect(err.retryAfter).toBe(540);
		expect(errorText(err)).toBe('Too many tries. Try again in 9 minutes.');
	});

	it("says the pairing's wait once, in the page's words", async () => {
		fakeServer(() =>
			refusal(429, 'too_many_requests', 'Too many tries. Wait 30 seconds, then try again.', {
				'retry-after': '30'
			})
		);
		const e = await api.pair({ address: 'https://r.example', code: 'X' }).catch((e) => e);
		expect(errorText(e)).toBe('Too many tries. Try again in 30 seconds.');
	});

	it('tells the page when the session has ended, not when a password is wrong', async () => {
		const ended = vi.fn();
		onSignedOut(ended);
		fakeServer((a) =>
			a.path === '/api/password'
				? refusal(401, 'wrong_password', "That password isn't right.")
				: refusal(401, 'signed_out', 'Sign in first.')
		);
		await expect(api.password('old one here', 'new one here')).rejects.toThrow(
			"That password isn't right."
		);
		expect(ended).not.toHaveBeenCalled();
		await expect(api.state()).rejects.toThrow('Sign in first.');
		expect(ended).toHaveBeenCalledTimes(1);
	});

	it("says so when the Rollcall Connector can't be reached", async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => {
				throw new TypeError('Failed to fetch');
			})
		);
		const e = await api.state().catch((e: unknown) => e);
		expect(errorText(e)).toBe("Can't reach the Rollcall Connector. Check that it's running.");
	});
});

describe('waitText', () => {
	it('says seconds under a minute, and whole minutes after', () => {
		expect(waitText(1)).toBe('1 second');
		expect(waitText(45)).toBe('45 seconds');
		expect(waitText(60)).toBe('1 minute');
		expect(waitText(61)).toBe('2 minutes');
	});
});
