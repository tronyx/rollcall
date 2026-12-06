// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from '#lib/api/client.ts';
import { session } from '#lib/state/session.svelte.ts';
import { makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import ViewOnlyNotice from './ViewOnlyNotice.svelte';

/** A server that has made the account view only since the page loaded. */
function viewOnlyServer() {
	return fakeServer((a) =>
		a.method === 'GET'
			? { user: makeUser('viewer'), setup_needed: false }
			: refusal(403, 'view_only', "This account is view only, so it can't change anything.")
	);
}

beforeEach(() => {
	vi.useFakeTimers({ shouldAdvanceTime: true });
	session.user = makeUser('member');
});
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	session.user = null;
});

describe('the view-only notice', () => {
	it('stays out of the way until a change is refused for being view only', async () => {
		viewOnlyServer();
		render(ViewOnlyNotice);
		expect(screen.queryByRole('alert')).toBeNull();

		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		const notice = await screen.findByRole('alert');
		expect(notice.textContent).toContain('Your account is view only.');
	});

	it('reads the account again, so the pages stop offering what it cannot do', async () => {
		const asked = viewOnlyServer();
		render(ViewOnlyNotice);
		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		await waitFor(() => expect(session.user?.role).toBe('viewer'));
		expect(asked.map((a) => `${a.method} ${a.path}`)).toEqual([
			'POST /spools/abc/weight',
			'GET /auth/status'
		]);
	});

	it('is not shown for a change refused for another reason', async () => {
		fakeServer(() => refusal(403, 'forbidden', 'Only an admin can do that.'));
		render(ViewOnlyNotice);
		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		await vi.advanceTimersByTimeAsync(100);
		expect(screen.queryByRole('alert')).toBeNull();
	});

	it('goes away on OK, or by itself after a while', async () => {
		viewOnlyServer();
		render(ViewOnlyNotice);
		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		await fireEvent.click(await screen.findByRole('button', { name: 'OK' }));
		expect(screen.queryByRole('alert')).toBeNull();

		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		await screen.findByRole('alert');
		await vi.advanceTimersByTimeAsync(8_000);
		await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
	});

	it('stops listening when it leaves the page', async () => {
		viewOnlyServer();
		const { unmount } = render(ViewOnlyNotice);
		unmount();
		await api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 }).catch(() => {});
		await vi.advanceTimersByTimeAsync(100);
		expect(session.user?.role).toBe('member');
	});
});
