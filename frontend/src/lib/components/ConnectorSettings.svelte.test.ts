// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Connector, User } from '#lib/api/types.ts';
import { makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';
import { resetServerClock } from '#lib/state/serverClock.ts';
import { session } from '#lib/state/session.svelte.ts';
import { okToLeave } from '#lib/state/unsaved.svelte.ts';
import ConnectorSettings from './ConnectorSettings.svelte';

// The events stream, stood in for: `changed()` is the server saying a connector changed.
const live = vi.hoisted(() => ({ run: null as null | (() => void), topics: [] as string[] }));
vi.mock('#lib/state/live.ts', () => ({
	onLiveChange: (topics: string[], fn: () => void) => {
		live.topics = topics;
		live.run = fn;
		return () => (live.run = null);
	}
}));

// The clipboard, stood in for: what was copied.
const clip = vi.hoisted(() => ({ texts: [] as string[] }));
vi.mock('#lib/util/clipboard.ts', () => ({
	copyText: async (text: string) => {
		clip.texts.push(text);
		return true;
	}
}));

const DOCS = 'https://docs.rollcallapp.dev/connector/';
const REMOVE_QUESTION =
	'Remove this Rollcall Connector? Printers that connect through it are turned off until you choose another way to reach them.';

const connector = (over: Partial<Connector> = {}): Connector => ({
	id: 'h1',
	name: 'Garage',
	paired: true,
	connected: false,
	platform: 'linux-x86_64',
	version: '0.1.0',
	protocol: 1,
	slices_owner_id: null,
	last_seen_at: '2026-12-20T10:00:00Z',
	created_at: '2026-12-01T10:00:00Z',
	...over
});

/**
 * A server with these connectors, that adds, renames and removes them. Its
 * clock is `ahead` ms ahead of the device's; `refuse` is what it answers
 * instead, for the requests it is given.
 */
function server(
	start: Connector[] = [connector()],
	{
		disabled = [] as string[],
		ahead = 0,
		refuse = (() => null) as (a: Asked) => unknown,
		users = [] as User[]
	} = {}
) {
	let list = [...start];
	const asked = fakeServer((a: Asked) => {
		const no = refuse(a);
		if (no) return no;
		if (a.path === '/time') return { now: new Date(Date.now() + ahead).toISOString() };
		if (a.path === '/connectors' && a.method === 'GET') return list;
		if (a.path === '/users') return users;
		if (a.path === '/connectors' && a.method === 'POST') {
			const { name } = a.body as { name: string };
			list = [
				...list,
				connector({
					id: 'h2',
					name,
					paired: false,
					platform: null,
					version: null,
					protocol: null,
					last_seen_at: null
				})
			];
			return {
				id: 'h2',
				code: '7KQ2-MX9P-4TRD',
				expires_at: new Date(Date.now() + ahead + 10 * 60_000).toISOString()
			};
		}
		const id = a.path.replace('/connectors/', '');
		if (a.method === 'PATCH') {
			const change = a.body as Partial<Connector>;
			list = list.map((h) => (h.id === id ? { ...h, ...change } : h));
			return list.find((h) => h.id === id);
		}
		if (a.method === 'DELETE') {
			list = list.filter((h) => h.id !== id);
			return { disabled };
		}
		return refusal(404, 'not_found', 'Not found.');
	});
	return {
		asked,
		/** What the connector program does: trades the code for its key. */
		pair: (id: string) => (list = list.map((h) => (h.id === id ? { ...h, paired: true } : h))),
		/** The code ran out unused: the server drops the connector. */
		drop: (id: string) => (list = list.filter((h) => h.id !== id))
	};
}

async function add(name: string) {
	await fireEvent.input(await screen.findByLabelText('Name'), { target: { value: name } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add a Rollcall Connector' }));
	return screen.findByText('7KQ2-MX9P-4TRD');
}

beforeEach(() => {
	session.user = makeUser('admin');
	resetServerClock();
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	session.user = null;
	live.run = null;
	clip.texts = [];
});

const FORBIDDEN = refusal(
	403,
	'forbidden',
	'Only an admin can connect printers through a Rollcall Connector while local network addresses are off for everyone else.'
);
/** Long enough for an answer to be taken in. */
const settle = () => new Promise((r) => setTimeout(r, 30));
/** The box with the pairing code in it. */
const codeBox = () =>
	screen.getByRole('group', { name: 'Pairing code' }).closest<HTMLElement>('[tabindex]')!;

describe('Settings › Apps and printers: Rollcall Connectors', () => {
	it('lists the Rollcall Connectors with what they run on, their version and when they were last seen', async () => {
		server([
			connector(),
			connector({ id: 'h3', name: 'Office', connected: true }),
			connector({
				id: 'h4',
				name: 'Shed',
				paired: false,
				platform: null,
				version: null,
				last_seen_at: null
			})
		]);
		render(ConnectorSettings);

		const garage = (await screen.findByText('Garage')).closest('li')!;
		expect(within(garage).getByText('Not connected')).toBeTruthy();
		expect(garage.textContent).toContain('linux-x86_64');
		expect(garage.textContent).toContain('Version 0.1.0');
		expect(garage.textContent).toContain('Last seen');

		const office = screen.getByText('Office').closest('li')!;
		expect(within(office).getByText('Connected')).toBeTruthy();

		const shed = screen.getByText('Shed').closest('li')!;
		expect(within(shed).getByText('Waiting for its pairing code')).toBeTruthy();
		expect(shed.textContent).not.toContain('Last seen');
		expect(live.topics).toEqual(['connectors']);
	});

	it('lets an admin add, rename and remove', async () => {
		server();
		render(ConnectorSettings);

		await screen.findByText('Garage');
		expect(screen.getByRole('button', { name: 'Add a Rollcall Connector' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Rename Garage' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Remove Garage' })).toBeTruthy();
		// The card says where to read how to run the connector program.
		expect(
			screen.getByRole('link', { name: 'How to run a Rollcall Connector' }).getAttribute('href')
		).toBe(DOCS);
		expect(screen.getByRole('link', { name: 'an app for Windows' }).getAttribute('href')).toBe(
			`${DOCS}#-on-windows`
		);
	});

	it('shows a member the list only', async () => {
		session.user = makeUser('member');
		server();
		render(ConnectorSettings);

		await screen.findByText('Garage');
		expect(screen.queryByRole('button', { name: 'Add a Rollcall Connector' })).toBeNull();
		expect(screen.queryByRole('button', { name: /Rename/ })).toBeNull();
		expect(screen.queryByRole('button', { name: /Remove/ })).toBeNull();
		expect(
			screen.getByRole('link', { name: 'How to run a Rollcall Connector' }).getAttribute('href')
		).toBe(DOCS);
		expect(
			screen.getByText(/Only an admin can add, rename or remove a Rollcall Connector/)
		).toBeTruthy();
	});

	it('shows nothing to an account that may not use Rollcall Connectors', async () => {
		session.user = makeUser('member');
		const asked = fakeServer(() => FORBIDDEN);
		const { container } = render(ConnectorSettings);

		await waitFor(() => expect(asked.length).toBe(1));
		await settle();
		expect(container.textContent?.trim()).toBe('');
	});

	it('asks a view-only account nothing and shows nothing', async () => {
		session.user = makeUser('viewer');
		const { asked } = server();
		const { container } = render(ConnectorSettings);

		await settle();
		window.dispatchEvent(new Event('focus'));
		await settle();
		expect(asked.length).toBe(0);
		expect(container.textContent?.trim()).toBe('');
	});

	it('says when the list could not be loaded', async () => {
		let down = true;
		server([connector()], {
			refuse: () => (down ? refusal(500, 'internal', 'Something went wrong.') : null)
		});
		render(ConnectorSettings);

		expect((await screen.findByRole('alert')).textContent).toContain('Something went wrong');
		expect(screen.queryByRole('button', { name: 'Add a Rollcall Connector' })).toBeNull();

		down = false;
		await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
		expect(await screen.findByText('Garage')).toBeTruthy();
		expect(screen.queryByRole('alert')).toBeNull();
		expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull();
	});

	it('shows the pairing code, the address and how long the code lasts, once', async () => {
		const { asked } = server();
		render(ConnectorSettings);

		await add('  Workshop  ');
		expect(asked.find((a) => a.method === 'POST')?.body).toEqual({ name: 'Workshop' });
		const notice = codeBox();
		expect(notice.textContent).toContain('Workshop');
		// The address and the code are each tied to what they are called.
		const address = screen.getByRole('group', { name: "Rollcall's address" });
		expect(within(address).getByText(location.origin)).toBeTruthy();
		expect(
			within(screen.getByRole('group', { name: 'Pairing code' })).getByText('7KQ2-MX9P-4TRD')
		).toBeTruthy();
		expect(notice.textContent).toMatch(/The code works once, for (10:00|9:5\d) more/);
		// Focus is on the box, so a screen reader reads it.
		await waitFor(() => expect(document.activeElement).toBe(notice));
		// The new connector is in the list, waiting.
		const list = await screen.findByRole('list');
		const row = (await within(list).findByText('Workshop')).closest('li')!;
		expect(within(row).getByText('Waiting for its pairing code')).toBeTruthy();
		// The name box is empty again.
		expect((screen.getByLabelText('Name') as HTMLInputElement).value).toBe('');

		// Done hides it for good: nothing asks the server for it again.
		await fireEvent.click(within(notice).getByRole('button', { name: 'Done' }));
		expect(screen.queryByText('7KQ2-MX9P-4TRD')).toBeNull();
		expect(asked.filter((a) => a.method === 'POST').length).toBe(1);
	});

	it('keeps the ticking clock out of what a screen reader is told', async () => {
		server();
		render(ConnectorSettings);
		await add('Workshop');

		const clock = screen.getByText(/The code works once, for [0-9:]+ more/);
		expect(clock.closest('[role="status"]')).toBeNull();
		expect(clock.getAttribute('aria-live')).toBe('off');
		// The code's appearance is told, once.
		expect(
			screen.getByText(/Enter these in the Rollcall Connector program/).closest('[role="status"]')
		).toBeTruthy();
	});

	it('says that the address only works on this computer when it does', async () => {
		server();
		render(ConnectorSettings);
		await add('Workshop');

		// The tests run at http://localhost:3000.
		expect(
			screen.getByText(
				'This address only works on this computer. Use the address other devices on your network use for Rollcall.'
			)
		).toBeTruthy();
	});

	it('copies the address and the code', async () => {
		server();
		render(ConnectorSettings);
		await add('Workshop');

		await fireEvent.click(screen.getByRole('button', { name: 'Copy address' }));
		expect(await screen.findByRole('button', { name: 'Copied' })).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Copy code' }));
		await waitFor(() => expect(clip.texts).toEqual([location.origin, '7KQ2-MX9P-4TRD']));
		// Only the one just copied says so.
		expect(await screen.findByRole('button', { name: 'Copy address' })).toBeTruthy();
	});

	it('keeps the code when the device’s clock is 15 minutes ahead of the server’s', async () => {
		server([connector()], { ahead: -15 * 60_000 });
		render(ConnectorSettings);
		await add('Workshop');

		await settle();
		expect(screen.getByText('7KQ2-MX9P-4TRD')).toBeTruthy();
		expect(codeBox().textContent).toMatch(/The code works once, for (10:00|9:5\d) more/);
	});

	it('keeps the code, without a clock, when the server’s time can’t be asked', async () => {
		server([connector()], {
			// By the device's clock alone the code would have run out already.
			ahead: -15 * 60_000,
			refuse: (a) => (a.path === '/time' ? refusal(500, 'internal', 'No.') : null)
		});
		render(ConnectorSettings);
		await add('Workshop');

		await settle();
		expect(screen.getByText('7KQ2-MX9P-4TRD')).toBeTruthy();
		expect(codeBox().textContent).toContain('The code works once, for 10 minutes.');
	});

	it('asks before the page is left while the code is shown', async () => {
		server();
		render(ConnectorSettings);
		let asked = '';
		const ask = (q: string) => ((asked = q), false);
		await screen.findByText('Garage');
		expect(okToLeave(ask)).toBe(true);

		await add('Workshop');
		expect(okToLeave(ask)).toBe(false);
		expect(asked).toBe("The pairing code won't be shown again. Leave this page?");

		await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
		expect(okToLeave(ask)).toBe(true);
	});

	it('takes the code away once the Rollcall Connector has paired', async () => {
		const s = server();
		render(ConnectorSettings);
		await add('Workshop');

		s.pair('h2');
		live.run!();

		await waitFor(() => expect(screen.queryByText('7KQ2-MX9P-4TRD')).toBeNull());
		expect(screen.getByText('Workshop is paired.').closest('[role="status"]')).toBeTruthy();
		const row = within(screen.getByRole('list')).getByText('Workshop').closest('li')!;
		expect(within(row).getByText('Not connected')).toBeTruthy();
	});

	it('takes the code away when it has run out', async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true });
		const s = server();
		render(ConnectorSettings);
		await add('Workshop');

		// With a minute left, a screen reader is told once.
		expect(screen.queryByText('The pairing code runs out in 1 minute.')).toBeNull();
		await vi.advanceTimersByTimeAsync(9 * 60_000 + 5_000);
		expect(
			screen.getByText('The pairing code runs out in 1 minute.').closest('[role="status"]')
		).toBeTruthy();
		expect(screen.getByText('7KQ2-MX9P-4TRD')).toBeTruthy();

		s.drop('h2');
		await vi.advanceTimersByTimeAsync(60_000);

		await waitFor(() => expect(screen.queryByText('7KQ2-MX9P-4TRD')).toBeNull());
		expect(screen.getByText(/ran out/).closest('[role="status"]')).toBeTruthy();
		expect(screen.queryByText('The pairing code runs out in 1 minute.')).toBeNull();
		await waitFor(() => expect(screen.queryByText('Workshop')).toBeNull());
	});

	describe('whose slices it sends', () => {
		const me = makeUser('admin');
		const mel = { ...makeUser('member'), id: 'u-mel', username: 'mel' };
		const vic = { ...makeUser('viewer'), id: 'u-vic', username: 'vic' };
		const choice = async () =>
			(await screen.findByLabelText('Log its slices under')) as HTMLSelectElement;
		const offered = (s: HTMLSelectElement) => [...s.options].map((o) => o.text.trim());

		it('is nobody at first, and an admin chooses, their own account first', async () => {
			const { asked } = server([connector()], { users: [mel, vic, me] });
			render(ConnectorSettings);
			const select = await choice();
			expect(select.value).toBe('');
			expect(offered(select)).toEqual(['Nobody', `${me.username} (you)`, 'mel']);

			await fireEvent.change(select, { target: { value: 'u-mel' } });
			await waitFor(() => expect(select.disabled).toBe(false));
			expect(select.value).toBe('u-mel');
			await fireEvent.change(select, { target: { value: '' } });
			await waitFor(() => expect(asked.filter((a) => a.method === 'PATCH')).toHaveLength(2));
			expect(asked.filter((a) => a.method === 'PATCH').map((a) => a.body)).toEqual([
				{ slices_owner_id: 'u-mel' },
				{ slices_owner_id: null }
			]);
		});

		it('goes back to what it was when that is refused', async () => {
			server([connector({ slices_owner_id: 'u-mel' })], {
				users: [me, mel],
				refuse: (a) =>
					a.method === 'PATCH' ? refusal(400, 'bad_request', 'No such account.') : null
			});
			render(ConnectorSettings);
			const select = await choice();
			expect(select.value).toBe('u-mel');
			await fireEvent.change(select, { target: { value: me.id } });
			expect(await screen.findByText('No such account.')).toBeTruthy();
			expect(select.value).toBe('u-mel');
		});

		it('still shows an account that is view-only now', async () => {
			server([connector({ slices_owner_id: 'u-vic' })], { users: [me, mel, vic] });
			render(ConnectorSettings);
			const select = await choice();
			expect(select.value).toBe('u-vic');
			expect(offered(select)).toContain('vic (view only)');
		});

		it('is no choice for a member, or before the Rollcall Connector is paired', async () => {
			session.user = makeUser('member');
			const { asked } = server([connector()], { users: [me] });
			const { unmount } = render(ConnectorSettings);
			await screen.findByText('Garage');
			expect(screen.queryByLabelText('Log its slices under')).toBeNull();
			expect(asked.some((a) => a.path === '/users')).toBe(false);
			unmount();

			session.user = me;
			server([connector({ paired: false })], { users: [me] });
			render(ConnectorSettings);
			await screen.findByText('Garage');
			await settle();
			expect(screen.queryByLabelText('Log its slices under')).toBeNull();
		});
	});

	it('renames a Rollcall Connector', async () => {
		const { asked } = server();
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Rename Garage' }));
		const box = screen.getByLabelText('New name for Garage') as HTMLInputElement;
		expect(box.value).toBe('Garage');
		await waitFor(() => expect(document.activeElement).toBe(box));
		await fireEvent.input(box, { target: { value: 'Basement ' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		expect(await screen.findByText('Basement')).toBeTruthy();
		expect(asked.find((a) => a.method === 'PATCH')).toMatchObject({
			path: '/connectors/h1',
			body: { name: 'Basement' }
		});
		expect(screen.queryByLabelText('New name for Garage')).toBeNull();
		// Focus is back on the button that opened the box.
		const again = screen.getByRole('button', { name: 'Rename Basement' });
		await waitFor(() => expect(document.activeElement).toBe(again));

		await fireEvent.click(again);
		await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
		await waitFor(() =>
			expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Rename Basement' }))
		);
	});

	it('says why when the server refuses a change', async () => {
		server([connector()], {
			refuse: (a) =>
				a.method === 'PATCH' ? refusal(403, 'forbidden', 'Only an admin can do that.') : null
		});
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Rename Garage' }));
		await fireEvent.input(screen.getByLabelText('New name for Garage'), {
			target: { value: 'Basement' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		expect((await screen.findByRole('alert')).textContent).toBe('Only an admin can do that.');
		// The name is as it was, and the box is still open.
		expect(screen.getByLabelText('New name for Garage')).toBeTruthy();
	});

	it('asks before it removes a Rollcall Connector', async () => {
		const { asked } = server();
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Remove Garage' }));
		expect(screen.getByText(REMOVE_QUESTION)).toBeTruthy();
		expect(asked.some((a) => a.method === 'DELETE')).toBe(false);

		// Keeping it changes nothing.
		await fireEvent.click(screen.getByRole('button', { name: 'Keep' }));
		expect(screen.queryByText(REMOVE_QUESTION)).toBeNull();
		expect(asked.some((a) => a.method === 'DELETE')).toBe(false);
		expect(screen.getByText('Garage')).toBeTruthy();
		await waitFor(() =>
			expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Remove Garage' }))
		);
	});

	it('removes a Rollcall Connector and says how many printers that turned off', async () => {
		const { asked } = server([connector()], { disabled: ['p1', 'p2'] });
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Remove Garage' }));
		await fireEvent.click(
			within(screen.getByRole('group', { name: REMOVE_QUESTION })).getByRole('button', {
				name: 'Remove'
			})
		);

		await waitFor(() => expect(screen.queryByText('Garage')).toBeNull());
		expect(asked.find((a) => a.method === 'DELETE')?.path).toBe('/connectors/h1');
		expect(
			screen
				.getByText(
					'Garage is removed. 2 printers that connected through it are turned off. Choose another way to reach them under Printers › Connection.'
				)
				.closest('[role="status"]')
		).toBeTruthy();
		// The row is gone: focus is on the card's heading.
		await waitFor(() =>
			expect(document.activeElement).toBe(
				screen.getByRole('heading', { name: 'Rollcall Connectors' })
			)
		);
	});

	it('says so for one printer', async () => {
		server([connector(), connector({ id: 'h3', name: 'Office' })], { disabled: ['p1'] });
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Remove Garage' }));
		await fireEvent.click(
			within(screen.getByRole('group', { name: REMOVE_QUESTION })).getByRole('button', {
				name: 'Remove'
			})
		);
		expect(
			await screen.findByText(
				'Garage is removed. 1 printer that connected through it is turned off. Choose another way to reach it under Printers › Connection.'
			)
		).toBeTruthy();
	});

	it('says only that it is removed when no printer used it', async () => {
		server();
		render(ConnectorSettings);

		await fireEvent.click(await screen.findByRole('button', { name: 'Remove Garage' }));
		await fireEvent.click(
			within(screen.getByRole('group', { name: REMOVE_QUESTION })).getByRole('button', {
				name: 'Remove'
			})
		);
		expect(await screen.findByText('Garage is removed.')).toBeTruthy();
	});

	it('reloads the list when a Rollcall Connector changes somewhere else', async () => {
		const { asked } = server();
		render(ConnectorSettings);
		await screen.findByText('Garage');
		const before = asked.filter((a) => a.path === '/connectors').length;

		live.run!();

		await waitFor(() =>
			expect(asked.filter((a) => a.path === '/connectors').length).toBe(before + 1)
		);
	});

	it('reloads when the window is looked at again, and goes when the list is refused then', async () => {
		let allowed = true;
		const { asked } = server([connector()], {
			refuse: (a) => (a.path === '/connectors' && !allowed ? FORBIDDEN : null)
		});
		session.user = makeUser('member');
		const { container } = render(ConnectorSettings);
		await screen.findByText('Garage');

		// An admin turned local network addresses off for everyone else.
		allowed = false;
		window.dispatchEvent(new Event('focus'));
		await waitFor(() => expect(container.textContent?.trim()).toBe(''));

		// And on again: the card is back.
		allowed = true;
		window.dispatchEvent(new Event('focus'));
		expect(await screen.findByText('Garage')).toBeTruthy();
		expect(asked.filter((a) => a.path === '/connectors').length).toBe(3);
	});
});
