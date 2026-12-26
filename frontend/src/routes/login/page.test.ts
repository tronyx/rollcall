// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';

const goto = vi.fn(async () => {});
vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto }));
vi.mock('$app/state', () => ({
	page: { url: new URL('http://rollcall.test/login?next=%2Fspools%3Fstatus%3Dopen') }
}));

const { default: Page } = await import('./+page.svelte');
const { session } = await import('#lib/state/session.svelte.ts');
const { hosting } = await import('#lib/state/hosting.svelte.ts');

const NOT_KEPT =
	"You're signed in, but this browser didn't keep the sign-in. Check that cookies are allowed for this site, and that you're using the address Rollcall is set up for.";

const anonymous = {
	setup_needed: false,
	setup_code_needed: false,
	registration_enabled: false,
	user: null,
	hosted: null
};

/**
 * A server nobody is signed in to, that takes the sign-in; `after` is what
 * it says when asked who is signed in after that.
 */
function server(after: () => unknown, before: object = anonymous): Asked[] {
	let signedIn = false;
	return fakeServer((a) => {
		if (a.path === '/auth/login' || a.path === '/auth/register') {
			signedIn = true;
			return makeUser('member');
		}
		return signedIn ? after() : before;
	});
}

async function signIn() {
	render(Page);
	await fireEvent.input(await screen.findByLabelText('Username'), { target: { value: 'sam' } });
	await fireEvent.input(screen.getByLabelText('Password'), {
		target: { value: 'correct horse battery' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
}

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	goto.mockClear();
	session.user = null;
	hosting.hosted = false;
	hosting.known = false;
});

describe('signing in', () => {
	it('learns whether Rollcall is hosted before it shows the app', async () => {
		const asked = server(() => ({ ...anonymous, user: makeUser('member'), hosted: true }));
		await signIn();

		await waitFor(() => expect(goto).toHaveBeenCalledTimes(1));
		expect(goto).toHaveBeenCalledWith('/spools?status=open', { replaceState: true });
		expect(hosting.hosted).toBe(true);
		expect(session.user?.username).toBe('sam');
		expect(asked.map((a) => `${a.method} ${a.path}`)).toEqual([
			'GET /auth/status',
			'POST /auth/login',
			'GET /auth/status'
		]);
	});

	it("says so when the browser didn't keep the sign-in, and stays", async () => {
		server(() => anonymous);
		await signIn();

		expect((await screen.findByRole('alert')).textContent).toContain(NOT_KEPT);
		expect(goto).not.toHaveBeenCalled();
		expect(session.user).toBeNull();
		expect(hosting.known).toBe(false);
	});

	it("turns to the sign-in form when a new account's sign-in wasn't kept", async () => {
		const asked = server(() => anonymous, { ...anonymous, registration_enabled: true });
		render(Page);
		await fireEvent.click(await screen.findByRole('button', { name: 'Create an account' }));
		await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'sam' } });
		await fireEvent.input(screen.getByLabelText(/^Password\s+At least/), {
			target: { value: 'correct horse battery' }
		});
		await fireEvent.input(screen.getByLabelText('Password again'), {
			target: { value: 'correct horse battery' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Create account' }));

		expect((await screen.findByRole('alert')).textContent).toContain(NOT_KEPT);
		// The account exists now: making it again would say the name is taken.
		expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Sign in' })).toBeTruthy();
		expect(screen.queryByLabelText('Password again')).toBeNull();
		expect(goto).not.toHaveBeenCalled();
		expect(asked.map((a) => a.path)).toEqual(['/auth/status', '/auth/register', '/auth/status']);
	});

	it("turns to the sign-in form when the first account's sign-in wasn't kept", async () => {
		server(() => anonymous, { ...anonymous, setup_needed: true });
		render(Page);
		expect(await screen.findByRole('heading', { name: 'Create the admin account' })).toBeTruthy();
		await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'sam' } });
		await fireEvent.input(screen.getByLabelText(/^Password\s+At least/), {
			target: { value: 'correct horse battery' }
		});
		await fireEvent.input(screen.getByLabelText('Password again'), {
			target: { value: 'correct horse battery' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Create account' }));

		expect((await screen.findByRole('alert')).textContent).toContain(NOT_KEPT);
		expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
		expect(screen.queryByLabelText('Password again')).toBeNull();
		expect(goto).not.toHaveBeenCalled();
	});

	it('goes on into the app when it could not ask, by its own navigation', async () => {
		const replace = vi.fn();
		const assign = vi.fn();
		vi.stubGlobal('location', {
			...window.location,
			origin: 'http://rollcall.test',
			replace,
			assign
		});
		server(() => refusal(500, 'internal', 'Something went wrong.'));
		await signIn();

		await waitFor(() => expect(goto).toHaveBeenCalledTimes(1));
		expect(goto).toHaveBeenCalledWith('/spools?status=open', { replaceState: true });
		expect(session.user?.username).toBe('sam');
		// Not known yet: the layout asks once someone is signed in.
		expect(hosting.known).toBe(false);
		expect(replace).not.toHaveBeenCalled();
		expect(assign).not.toHaveBeenCalled();
		expect(screen.queryByRole('alert')).toBeNull();
	});
});
