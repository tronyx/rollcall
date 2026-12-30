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
	kind: 'person' as const,
	company: null,
	payment_days: null,
	tags: [] as string[],
	tax: {
		status: 'taxable' as const,
		exempt_reason: null,
		exempt_region: null,
		exempt_certificate: null,
		exempt_until: null,
		tax_id: null
	},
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

describe("a customer's tags", () => {
	afterEach(() => vi.unstubAllGlobals());

	it('are typed with commas between, and saved with them', async () => {
		const asked = fakeServer(() => ({ ...robin, tags: ['school'] }));
		render(CustomerEditDialog, { open: true, customer: { ...robin, tags: ['school'] } as never });
		const field = screen.getByLabelText(/^Tags/) as HTMLInputElement;
		expect(field.value).toBe('school');
		const user = userEvent.setup();
		await user.type(field, ', Wholesale');
		await user.click(screen.getByRole('button', { name: 'Save' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect(asked.find((a) => a.method === 'PUT')!.body).toMatchObject({
			tags: ['school', 'Wholesale']
		});
	});
});

describe('a business customer', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('is added by its name, with no one in particular to deal with', async () => {
		const asked = fakeServer(() => ({ ...robin, kind: 'business', company: 'Maple & Co.' }));
		render(CustomerEditDialog, { open: true });
		const user = userEvent.setup();
		await user.click(screen.getByRole('radio', { name: 'Business' }));
		await user.type(screen.getByLabelText(/^Business name/), 'Maple & Co.');
		expect(screen.getByLabelText('Contact')).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Add customer' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'POST')).toBe(true));
		expect(asked.find((a) => a.method === 'POST')!.body).toMatchObject({
			kind: 'business',
			company: 'Maple & Co.',
			name: ''
		});
	});

	it('opens a business with its name and contact', async () => {
		fakeServer(() => []);
		render(CustomerEditDialog, {
			open: true,
			customer: { ...robin, name: 'Jo Park', kind: 'business', company: 'Maple & Co.' } as never
		});
		expect((screen.getByRole('radio', { name: 'Business' }) as HTMLInputElement).checked).toBe(
			true
		);
		expect((screen.getByLabelText(/^Business name/) as HTMLInputElement).value).toBe('Maple & Co.');
		expect((screen.getByLabelText('Contact') as HTMLInputElement).value).toBe('Jo Park');
		// Named by the business, as everywhere else.
		expect(screen.getByRole('dialog', { name: 'Edit Maple & Co.' })).toBeTruthy();
	});
});

describe('a customer who may already be here', () => {
	afterEach(() => vi.unstubAllGlobals());

	const sam = { ...robin, id: 'c1', name: 'Sam Lee', email: 'sam@example.com', order_count: 2 };

	it('is named, with what is the same, once an email is typed', async () => {
		const asked = fakeServer(({ path }) => {
			if (path.startsWith('/customers/matches')) return [{ customer: sam, on: ['email', 'name'] }];
			return robin;
		});
		const onuse = vi.fn();
		render(CustomerEditDialog, { open: true, onuse });
		const user = userEvent.setup();
		await user.type(screen.getByLabelText('Email'), 'SAM@example.com');
		await user.tab();
		const note = await screen.findByRole('status', { name: 'Already a customer?' });
		expect(within(note).getByText(/same email and name/)).toBeTruthy();
		expect(within(note).getByRole('link', { name: 'Sam Lee' }).getAttribute('href')).toBe(
			'/shop/customers/[id]'
		);
		const ask = asked.find((a) => a.path.startsWith('/customers/matches'))!;
		expect(ask.path).toContain('email=SAM%40example.com');
		await user.click(within(note).getByRole('button', { name: 'Use Sam Lee' }));
		expect(onuse).toHaveBeenCalledWith(sam);
		// Not one more customer.
		expect(asked.some((a) => a.method === 'POST')).toBe(false);
	});

	it('is not looked for while changing a customer with nothing changed', async () => {
		const asked = fakeServer(() => []);
		render(CustomerEditDialog, { open: true, customer: sam });
		const user = userEvent.setup();
		await user.click(screen.getByLabelText('Email'));
		await user.tab();
		expect(asked.some((a) => a.path.startsWith('/customers/matches'))).toBe(false);
	});
});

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

describe("a customer's tax", () => {
	afterEach(() => vi.unstubAllGlobals());

	it('is asked only while the shop works tax out', async () => {
		fakeServer(() => ({}));
		render(CustomerEditDialog, { open: true, customer: robin as never });
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByLabelText('Pays tax')).toBeNull();
	});

	it('can be an exemption with its certificate', async () => {
		const asked = fakeServer(({ path }) =>
			path === '/orders/tax' ? { enabled: true, country: 'US' } : robin
		);
		render(CustomerEditDialog, { open: true, customer: robin as never });
		const user = userEvent.setup();
		await user.selectOptions(await screen.findByLabelText('Pays tax'), 'exempt');
		await user.selectOptions(screen.getByLabelText(/^Why they're exempt/), 'resale');
		await user.type(screen.getByLabelText('Certificate number'), '4471');
		await user.type(screen.getByLabelText(/^State or region/), 'TX');
		await user.click(screen.getByRole('button', { name: 'Save' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect(asked.find((a) => a.method === 'PUT')!.body).toMatchObject({
			tax: {
				status: 'exempt',
				exempt_reason: 'resale',
				exempt_certificate: '4471',
				exempt_region: 'TX',
				exempt_until: null,
				tax_id: null
			}
		});
	});
});
