// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ConnectorState } from '#lib/api.ts';
import { done, fakeServer, makeState, refusal, writes, type Asked } from '#lib/testing/server.ts';
import Page from './+page.svelte';

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	vi.useRealTimers();
	sessionStorage.clear();
	history.replaceState(null, '', '/');
});

const PASSWORD = 'correct horse battery';

/** A connector whose session is `session`, with `state` and anything `more` answers. */
function connector(
	session: { setup_needed: boolean; signed_in: boolean },
	state: () => unknown = () => makeState(),
	more: (a: Asked) => unknown = () => done
): Asked[] {
	return fakeServer((a) => {
		if (a.path === '/api/session') return session;
		if (a.path === '/api/state') return state();
		return more(a);
	});
}

const signedIn = { setup_needed: false, signed_in: true };
const signedOut = { setup_needed: false, signed_in: false };

describe('setup', () => {
	const setupNeeded = { setup_needed: true, signed_in: false };

	async function setUp(code: string, password: string, again = password) {
		await fireEvent.input(await screen.findByLabelText('Setup code'), {
			target: { value: code }
		});
		await fireEvent.input(screen.getByLabelText('Password'), { target: { value: password } });
		await fireEvent.input(screen.getByLabelText('Password again'), {
			target: { value: again }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Set the password' }));
	}

	it('posts the code and password, then shows the Rollcall Connector', async () => {
		const asked = connector(setupNeeded);
		render(Page);
		await setUp(' ABCD-EFGH-JKLM ', PASSWORD);
		expect(await screen.findByText('garage-connector')).toBeTruthy();
		const setup = asked.find((a) => a.path === '/api/setup');
		expect(setup?.body).toEqual({ code: 'ABCD-EFGH-JKLM', password: PASSWORD });
		expect(setup?.headers['x-requested-with']).toBe('rollcall-connector');
	});

	it("shows the Rollcall Connector's error text", async () => {
		connector(setupNeeded, undefined, () =>
			refusal(401, 'wrong_code', "That setup code isn't right. It's in the container's log.")
		);
		render(Page);
		await setUp('ABCD-EFGH-JKLM', PASSWORD);
		expect(
			await screen.findByText("That setup code isn't right. It's in the container's log.")
		).toBeTruthy();
	});

	it("says so when the passwords don't match, and sends nothing", async () => {
		const asked = connector(setupNeeded);
		render(Page);
		await setUp('ABCD-EFGH-JKLM', PASSWORD, 'something else entirely');
		expect(await screen.findByText("The passwords don't match.")).toBeTruthy();
		expect(writes(asked)).toEqual([]);
	});
});

describe('signing in', () => {
	it('signs in with the password', async () => {
		const asked = connector(signedOut);
		render(Page);
		await fireEvent.input(await screen.findByLabelText('Password'), {
			target: { value: PASSWORD }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		const heading = await screen.findByRole('heading', { level: 1, name: 'garage-connector' });
		expect(asked.find((a) => a.path === '/api/login')?.body).toEqual({ password: PASSWORD });
		// Focus moves to the new screen's heading, so a screen reader says where it is.
		await waitFor(() => expect(document.activeElement).toBe(heading));
	});

	it("shows the Rollcall Connector's text and the wait after too many tries", async () => {
		connector(signedOut, undefined, () =>
			refusal(429, 'too_many_requests', 'Too many wrong tries. Try again in a few minutes.', {
				'retry-after': '30'
			})
		);
		render(Page);
		await fireEvent.input(await screen.findByLabelText('Password'), {
			target: { value: PASSWORD }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		expect(await screen.findByText('Too many tries. Try again in 30 seconds.')).toBeTruthy();
	});
});

describe('the Rollcall Connector', () => {
	it('shows its status, its printers and the pairing form when not paired', async () => {
		connector(signedIn, () => makeState({ address: null, status: { state: 'unpaired' } }));
		render(Page);
		expect(await screen.findByText('Not paired with Rollcall yet.')).toBeTruthy();
		expect(screen.getByLabelText("Rollcall's address")).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Printers' })).toBeTruthy();
		expect(screen.getByText('Version 0.9.3')).toBeTruthy();
	});

	it('says what Rollcall it is paired with, and unpairs', async () => {
		const asked = connector(signedIn);
		render(Page);
		expect(await screen.findByText('https://rollcall.example.com')).toBeTruthy();
		expect(screen.queryByLabelText("Rollcall's address")).toBeNull();
		await fireEvent.click(screen.getByRole('button', { name: 'Unpair' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Yes, unpair' }));
		await waitFor(() => expect(writes(asked)).toEqual(['POST /api/unpair']));
	});

	it('gives each screen one heading, and focuses it', async () => {
		connector(signedOut);
		render(Page);
		const login = await screen.findByRole('heading', { level: 1, name: 'Sign in' });
		await waitFor(() => expect(document.activeElement).toBe(login));
		expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1);
		cleanup();

		connector({ setup_needed: true, signed_in: false });
		render(Page);
		const setup = await screen.findByRole('heading', { level: 1, name: 'Set a password' });
		await waitFor(() => expect(document.activeElement).toBe(setup));
		expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1);
	});

	it('focuses the Sign in heading after signing out', async () => {
		connector(signedIn);
		render(Page);
		await fireEvent.click(await screen.findByRole('button', { name: 'Sign out' }));
		const heading = await screen.findByRole('heading', { level: 1, name: 'Sign in' });
		await waitFor(() => expect(document.activeElement).toBe(heading));
	});

	it('says how to pair a Rollcall Connector that needs an update again', async () => {
		connector(signedIn, () => makeState({ status: { state: 'needs_update' } }));
		render(Page);
		expect(
			await screen.findByText(
				'To pair it again, unpair it here, then enter a new pairing code from Rollcall.'
			)
		).toBeTruthy();
	});

	it('says a removed Rollcall Connector has to be paired again', async () => {
		connector(signedIn, () => makeState({ status: { state: 'removed' } }));
		render(Page);
		expect(
			await screen.findByText('This Rollcall Connector was removed from Rollcall. Pair it again.')
		).toBeTruthy();
	});

	it('keeps the new name in the field while it is saved', async () => {
		let name = 'garage-connector';
		let release = () => {};
		connector(
			signedIn,
			() => makeState({ name }),
			async (a) => {
				if (a.path === '/api/name') {
					name = (a.body as { name: string }).name;
					// The state asked for after saving waits until released.
					await new Promise<void>((r) => (release = r));
				}
				return done;
			}
		);
		render(Page);
		const field = (await screen.findByLabelText('Name')) as HTMLInputElement;
		await fireEvent.input(field, { target: { value: 'Garage' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
		await new Promise((r) => setTimeout(r, 20));
		expect(field.value).toBe('Garage');
		release();
		expect(await screen.findByText('Name saved.')).toBeTruthy();
		expect(field.value).toBe('Garage');
	});

	it('renames the Rollcall Connector', async () => {
		const asked = connector(signedIn);
		render(Page);
		const name = await screen.findByLabelText('Name');
		expect((name as HTMLInputElement).value).toBe('garage-connector');
		await fireEvent.input(name, { target: { value: 'Garage' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
		await waitFor(() => expect(writes(asked)).toEqual(['PUT /api/name']));
		expect(asked.find((a) => a.path === '/api/name')?.body).toEqual({ name: 'Garage' });
	});

	it('changes the password', async () => {
		const asked = connector(signedIn);
		render(Page);
		await fireEvent.input(await screen.findByLabelText('Current password'), {
			target: { value: PASSWORD }
		});
		await fireEvent.input(screen.getByLabelText('New password'), {
			target: { value: 'a new long password' }
		});
		await fireEvent.input(screen.getByLabelText('New password again'), {
			target: { value: 'a new long password' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Change password' }));
		expect(await screen.findByText(/Password changed\./)).toBeTruthy();
		expect(asked.find((a) => a.path === '/api/password')).toMatchObject({
			method: 'PUT',
			body: { current: PASSWORD, new: 'a new long password' }
		});
	});

	it('signs out', async () => {
		const asked = connector(signedIn);
		render(Page);
		await fireEvent.click(await screen.findByRole('button', { name: 'Sign out' }));
		expect(await screen.findByRole('button', { name: 'Sign in' })).toBeTruthy();
		expect(writes(asked)).toEqual(['POST /api/logout']);
	});

	it('goes back to signing in when the session has ended', async () => {
		let ended = false;
		connector(signedIn, () => (ended ? refusal(401, 'signed_out', 'Sign in first.') : makeState()));
		vi.useFakeTimers({ shouldAdvanceTime: true });
		render(Page);
		expect(await screen.findByText('garage-connector')).toBeTruthy();
		ended = true;
		await vi.advanceTimersByTimeAsync(5_000);
		expect(await screen.findByRole('button', { name: 'Sign in' })).toBeTruthy();
	});

	it('asks for the state every 5 seconds, and not while the page is hidden', async () => {
		let asks = 0;
		connector(signedIn, () => {
			asks++;
			return makeState() satisfies ConnectorState;
		});
		vi.useFakeTimers({ shouldAdvanceTime: true });
		render(Page);
		await screen.findByText('garage-connector');
		const first = asks;
		await vi.advanceTimersByTimeAsync(5_000);
		expect(asks).toBe(first + 1);

		Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
		document.dispatchEvent(new Event('visibilitychange'));
		await vi.advanceTimersByTimeAsync(20_000);
		expect(asks).toBe(first + 1);

		Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
		document.dispatchEvent(new Event('visibilitychange'));
		await vi.advanceTimersByTimeAsync(0);
		expect(asks).toBe(first + 2);
	});
});

describe('as an app on this computer', () => {
	/** An app's connector: `good` opens it once, and gives the session `s1`. */
	function app(good = 'c0de', state: () => unknown = () => makeState()): Asked[] {
		let left = [good];
		return fakeServer((a) => {
			const signed_in = a.headers['x-connector-session'] === 's1';
			if (a.path === '/api/session') return { local: true, setup_needed: false, signed_in };
			if (a.path === '/api/open') {
				const { code } = a.body as { code: string };
				if (!left.includes(code)) return refusal(401, 'wrong_code', 'Open it again.');
				left = [];
				return { session: 's1' };
			}
			if (!signed_in) return refusal(401, 'signed_out', 'Open it again.');
			return a.path === '/api/state' ? state() : done;
		});
	}

	it('swaps the code in the address for a session, and takes it out', async () => {
		history.replaceState(null, '', '/#open=c0de');
		const asked = app();
		render(Page);
		expect(await screen.findByRole('heading', { level: 1, name: 'garage-connector' })).toBeTruthy();
		expect(location.hash).toBe('');
		expect(asked.find((a) => a.path === '/api/open')?.body).toEqual({ code: 'c0de' });
		expect(asked.find((a) => a.path === '/api/state')?.headers['x-connector-session']).toBe('s1');
		// Nothing about a password.
		expect(screen.queryByRole('button', { name: 'Sign out' })).toBeNull();
		expect(screen.queryByText('Change password')).toBeNull();
		expect(screen.getByRole('button', { name: 'Save name' })).toBeTruthy();
	});

	it('keeps its session when the tab is loaded again', async () => {
		sessionStorage.setItem('connector-session', 's1');
		app();
		render(Page);
		expect(await screen.findByRole('heading', { level: 1, name: 'garage-connector' })).toBeTruthy();
	});

	it.each(['/', '/#open=used'])('says where to open it from at %s', async (at) => {
		history.replaceState(null, '', at);
		app();
		render(Page);
		expect(
			await screen.findByRole('heading', { level: 1, name: 'Open this page from the icon' })
		).toBeTruthy();
		expect(screen.queryByLabelText('Password')).toBeNull();
	});

	it('says so again when the session ends', async () => {
		sessionStorage.setItem('connector-session', 's1');
		app('c0de', () => refusal(401, 'signed_out', 'Open it again.'));
		render(Page);
		expect(
			await screen.findByRole('heading', { level: 1, name: 'Open this page from the icon' })
		).toBeTruthy();
	});

	it('gives up when the app is gone, which starts again elsewhere', async () => {
		vi.useFakeTimers();
		sessionStorage.setItem('connector-session', 's1');
		let gone = false;
		let asks = 0;
		app('c0de', () => {
			asks++;
			if (gone) throw new TypeError('Failed to fetch');
			return makeState();
		});
		render(Page);
		await vi.advanceTimersByTimeAsync(0);
		gone = true;
		await vi.advanceTimersByTimeAsync(10_000);
		expect(screen.getByRole('heading', { level: 1, name: 'garage-connector' })).toBeTruthy();
		await vi.advanceTimersByTimeAsync(5_000);
		expect(
			screen.getByRole('heading', { level: 1, name: 'Open this page from the icon' })
		).toBeTruthy();
		expect(sessionStorage.getItem('connector-session')).toBeNull();
		const then = asks;
		await vi.advanceTimersByTimeAsync(20_000);
		expect(asks).toBe(then);
	});

	it('says why no printers may be found', async () => {
		sessionStorage.setItem('connector-session', 's1');
		app();
		render(Page);
		expect(await screen.findByText(/Windows Firewall can keep this app/)).toBeTruthy();
	});
});

describe('slices', () => {
	const slices = { local: false, computers: [], waiting: 2, why: null, last: null, dropped: null };

	it('are shown when it takes them, and unpairing says how many go', async () => {
		connector(signedIn, () => makeState({ slices }));
		render(Page);
		expect(await screen.findByRole('heading', { name: 'Slices' })).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Unpair' }));
		expect(screen.getByText(/The 2 slices that are still waiting are dropped\./)).toBeTruthy();
	});

	it('are not shown before it is paired, or when it takes none', async () => {
		connector(signedIn, () => makeState({ address: null, status: { state: 'unpaired' }, slices }));
		render(Page);
		await screen.findByRole('heading', { level: 1, name: 'garage-connector' });
		expect(screen.queryByRole('heading', { name: 'Slices' })).toBeNull();
		cleanup();
		connector(signedIn);
		render(Page);
		await screen.findByRole('heading', { level: 1, name: 'garage-connector' });
		expect(screen.queryByRole('heading', { name: 'Slices' })).toBeNull();
	});
});
