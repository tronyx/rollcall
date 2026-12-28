// @vitest-environment jsdom
// One form adds a customer and their first address in one save, starts in
// Name, and asks before closing over changes not saved.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { session } from '#lib/state/session.svelte.ts';
import { fakeServer } from '#lib/testing/server.ts';
import CustomerEditDialog from './CustomerEditDialog.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const robin = {
	id: 'c9',
	name: 'Robin',
	email: null,
	phone: null,
	notes: null,
	addresses: [],
	created_at: '2026-12-01T10:00:00Z',
	archived_at: null,
	order_count: 0,
	open_orders: 0,
	last_ordered_on: null,
	spent: {},
	paid: {},
	owed: {}
};

describe('the customer form', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	function open(customer: typeof robin | null = null) {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method }) => (method === 'POST' || method === 'PUT' ? robin : []));
		const onsaved = vi.fn();
		render(CustomerEditDialog, { open: true, customer, onsaved });
		return { asked, onsaved };
	}

	it('adds a customer and their address in one save', async () => {
		const { asked, onsaved } = open();
		const user = userEvent.setup();
		const dialog = await screen.findByRole('dialog');
		await user.type(within(dialog).getByLabelText(/^Name/), 'Robin');
		await user.click(within(dialog).getByRole('button', { name: '+ Add an address' }));
		expect((within(dialog).getByLabelText(/^Name it/) as HTMLInputElement).value).toBe('Home');
		await user.type(within(dialog).getByLabelText(/^Street address/), '4 High St');
		await user.type(within(dialog).getByLabelText(/^City/), 'Springfield');
		await user.click(within(dialog).getByRole('button', { name: 'Add customer' }));
		await waitFor(() => expect(onsaved).toHaveBeenCalled());
		const post = asked.find((a) => a.method === 'POST' && a.path === '/customers')!;
		expect(post.body).toMatchObject({
			name: 'Robin',
			addresses: [{ label: 'Home', line1: '4 High St', city: 'Springfield' }]
		});
		expect(asked.filter((a) => a.method === 'POST')).toHaveLength(1);
	});

	it('sends no address when none was added', async () => {
		const { asked, onsaved } = open();
		const user = userEvent.setup();
		const dialog = await screen.findByRole('dialog');
		await user.type(within(dialog).getByLabelText(/^Name/), 'Robin');
		await user.click(within(dialog).getByRole('button', { name: 'Add customer' }));
		await waitFor(() => expect(onsaved).toHaveBeenCalled());
		expect(asked.find((a) => a.method === 'POST')!.body).toMatchObject({ addresses: [] });
	});

	it('starts in Name, with notes room for more than a line', async () => {
		open();
		const dialog = await screen.findByRole('dialog');
		await waitFor(() =>
			expect(document.activeElement).toBe(within(dialog).getByLabelText(/^Name/))
		);
		expect(within(dialog).getByLabelText('Notes').tagName).toBe('TEXTAREA');
	});

	it('asks before closing over changes, and stays open on No', async () => {
		open();
		const user = userEvent.setup();
		const dialog = await screen.findByRole('dialog');
		await user.type(within(dialog).getByLabelText(/^Name/), 'Rob');
		const ask = vi.spyOn(window, 'confirm').mockReturnValue(false);
		await user.click(within(dialog).getByRole('button', { name: 'Close' }));
		expect(ask).toHaveBeenCalledWith('Leave without saving your changes to the customer?');
		expect((dialog as HTMLDialogElement).open).toBe(true);
		await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
		expect((dialog as HTMLDialogElement).open).toBe(true);
		ask.mockReturnValue(true);
		await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
		expect((dialog as HTMLDialogElement).open).toBe(false);
	});

	it('closes without asking when nothing changed', async () => {
		open(robin);
		const user = userEvent.setup();
		const dialog = await screen.findByRole('dialog');
		const ask = vi.spyOn(window, 'confirm');
		await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
		expect(ask).not.toHaveBeenCalled();
		expect((dialog as HTMLDialogElement).open).toBe(false);
	});
});
