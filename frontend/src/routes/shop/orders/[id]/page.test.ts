// @vitest-environment jsdom
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { type Asked, fakeServer as server, refusal } from '#lib/testing/server.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { session } from '#lib/state/session.svelte.ts';
import Page from './+page.svelte';

/** The filament an order needs, for its card. */
let needs: object = { filaments: [], uncounted: [], more_colors: false };
const fakeServer = (answer: (asked: Asked) => unknown) =>
	server((a) => (/^\/orders\/[^/]+\/filament$/.test(a.path) ? needs : answer(a)));

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));
const where = vi.hoisted(() => ({
	params: { id: 'new' },
	url: new URL('http://rollcall.test/shop/orders/new')
}));
vi.mock('$app/state', () => ({ page: where }));

// The customer picker scrolls its list, which jsdom can't.
Element.prototype.scrollIntoView = () => {};

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

function person(id: string, name: string, over: Record<string, unknown> = {}) {
	return {
		id,
		name,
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
		owed: {},
		...over
	};
}

const people = [
	person('c1', 'Sam Lee', { email: 'sam@example.com', order_count: 2 }),
	person('c2', 'Sam Lee', { phone: '555-0142' }),
	person('c3', 'Maple & Co.', {
		email: 'orders@maple.example',
		owed: { USD: 54 },
		last_ordered_on: '2026-12-20',
		addresses: [
			place('a1', 'Shop', '4 High St', true, false),
			place('a2', 'Office', '9 Dock Rd', false, true)
		]
	})
];

function place(id: string, label: string, line1: string, ships: boolean, bills: boolean) {
	return {
		id,
		customer_id: 'c3',
		label,
		recipient: null,
		line1,
		line2: null,
		city: 'Springfield',
		region: null,
		postal_code: null,
		country: null,
		country_code: null,
		ships_default: ships,
		bills_default: bills
	};
}

function open() {
	session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
	const asked = fakeServer(({ method, path }) => {
		if (method === 'POST' && path === '/customers') return person('c9', 'Robin');
		if (path.startsWith('/customers/matches'))
			return path.includes('sam%40example.com') ? [{ customer: people[0], on: ['email'] }] : [];
		if (path === '/customers') return people;
		if (path.startsWith('/settings')) return { default_currency: 'USD' };
		return [];
	});
	render(Page);
	return asked;
}

describe('picking the customer of an order', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	it('finds them by typing, and tells two of the same name apart', async () => {
		open();
		const user = userEvent.setup();
		const field = await screen.findByRole('combobox', { name: 'Customer' });
		await user.click(field);
		await user.type(field, 'sam');
		const list = screen.getByRole('listbox', { name: 'Customer' });
		expect(within(list).getByText('sam@example.com · 2 orders')).toBeTruthy();
		expect(within(list).getByText('555-0142 · no orders')).toBeTruthy();
		expect(within(list).queryByText('Maple & Co.')).toBeNull();
		await user.click(within(list).getByText('555-0142 · no orders'));
		expect((field as HTMLInputElement).value).toBe('Sam Lee');
	});

	it('says what a picked customer owes', async () => {
		open();
		const user = userEvent.setup();
		const field = await screen.findByRole('combobox', { name: 'Customer' });
		await user.type(field, 'maple{Enter}');
		expect(await screen.findByText(/Owes \$54\.00/)).toBeTruthy();
		expect(screen.getByText('orders@maple.example')).toBeTruthy();
	});

	it("ships to and bills the customer's defaults, and sends both", async () => {
		const asked = open();
		const user = userEvent.setup();
		await user.type(await screen.findByRole('combobox', { name: 'Customer' }), 'maple{Enter}');
		const ship = screen.getByLabelText('Ship to') as HTMLSelectElement;
		const bill = screen.getByLabelText('Bill to') as HTMLSelectElement;
		expect(ship.value).toBe('a1');
		expect(bill.value).toBe('a2');
		await user.selectOptions(bill, 'Same as where it ships');
		await user.selectOptions(bill, 'a2');
		await user.type(screen.getByLabelText('What'), 'Sign');
		await user.click(screen.getByRole('button', { name: 'Add order' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/orders')).toBe(true)
		);
		const sent = asked.find((a) => a.method === 'POST' && a.path === '/orders')!.body as Record<
			string,
			unknown
		>;
		expect(sent.address_id).toBe('a1');
		expect(sent.billing_address_id).toBe('a2');
	});

	it('takes someone already here instead of adding them again', async () => {
		const asked = open();
		const user = userEvent.setup();
		const field = await screen.findByRole('combobox', { name: 'Customer' });
		await user.type(field, 'Samuel');
		await user.click(screen.getByText('+ Add "Samuel" as a new customer'));
		const dialog = await screen.findByRole('dialog');
		await user.type(within(dialog).getByLabelText('Email'), 'sam@example.com');
		await user.tab();
		await user.click(await within(dialog).findByRole('button', { name: 'Use Sam Lee' }));
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('Sam Lee'));
		expect(screen.getByText('sam@example.com')).toBeTruthy();
		expect(asked.some((a) => a.method === 'POST')).toBe(false);
	});

	it('adds someone new from what was typed, without saving the order', async () => {
		const asked = open();
		const user = userEvent.setup();
		const field = await screen.findByRole('combobox', { name: 'Customer' });
		await user.type(field, 'Robin');
		await user.click(screen.getByText('+ Add "Robin" as a new customer'));
		const dialog = await screen.findByRole('dialog');
		expect((within(dialog).getByLabelText(/^Name/) as HTMLInputElement).value).toBe('Robin');
		await user.click(within(dialog).getByRole('button', { name: 'Add customer' }));
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('Robin'));
		expect(asked.some((a) => a.method === 'POST' && a.path === '/customers')).toBe(true);
		expect(asked.some((a) => a.method === 'POST' && a.path.startsWith('/orders'))).toBe(false);
	});
});

/** A saved order, as the server gives it (wrapped, since it has a
 * `status` of its own). */
function saved(version: number, status = 'quote') {
	return { status: 200, body: order(version, status) };
}

function order(version: number, status: string) {
	return {
		id: 'o1',
		number: 1,
		customer_id: null,
		customer_name: null,
		address_id: null,
		address: null,
		customer_details: { name: null, email: null, phone: null, address: null, copied_at: null },
		status,
		source: null,
		external_ref: null,
		currency: 'USD',
		discount: 0,
		shipping: 0,
		tax: 0,
		ordered_on: '2026-12-01',
		due_date: null,
		delivery_method: 'ship',
		paid_at: null,
		shipped_at: null,
		archived_at: null,
		carrier: null,
		tracking: null,
		notes: null,
		invoice_note: null,
		created_at: '2026-12-01T12:00:00Z',
		updated_at: '2026-12-01T12:00:00Z',
		version,
		items: [],
		subtotal: 0,
		total: 0,
		pieces: 0,
		printed: 0,
		grams: 0,
		cost: null,
		profit: null,
		events: [],
		payments: [],
		amount_paid: 0,
		balance: 0
	};
}

describe('saving an order that changed after it was opened', () => {
	afterEach(() => {
		session.user = null;
		where.params.id = 'new';
		vi.unstubAllGlobals();
	});

	function openSaved(answer: (method: string, path: string, body: unknown) => unknown) {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method, path, body }) => {
			const got = answer(method, path, body);
			if (got !== undefined) return got;
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		return asked;
	}

	it('says so, and Reload shows the order as it is now', async () => {
		let version = 4;
		const asked = openSaved((method, path) => {
			if (method === 'PUT' && path === '/orders/o1')
				return refusal(409, 'conflict', 'This order changed after you opened it.');
			if (method === 'GET' && path === '/orders/o1') return saved(version);
		});
		const user = userEvent.setup();
		await user.type(await screen.findByLabelText(/^Notes/), 'Blue');
		version = 5;
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		expect(await screen.findByText(/changed after you opened it/)).toBeTruthy();
		const put = asked.find((a) => a.method === 'PUT');
		expect((put?.body as { version: number }).version).toBe(4);
		await user.click(screen.getByRole('button', { name: 'Reload' }));
		await waitFor(() => expect(screen.queryByText(/changed after you opened it/)).toBeNull());
		expect(asked.filter((a) => a.method === 'GET' && a.path === '/orders/o1')).toHaveLength(2);
	});

	it('saves from the version its own status change left', async () => {
		const asked = openSaved((method, path) => {
			if (method === 'POST' && path === '/orders/o1/status') return saved(5, 'confirmed');
			if (method === 'PUT' && path === '/orders/o1') return saved(6, 'confirmed');
			if (method === 'GET' && path === '/orders/o1') return saved(4);
		});
		const user = userEvent.setup();
		await screen.findByLabelText('Move to');
		await user.selectOptions(screen.getByLabelText('Move to'), 'confirmed');
		await user.click(screen.getByRole('button', { name: 'Set status' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/orders/o1/status')).toBe(true));
		await user.type(screen.getByLabelText(/^Notes/), 'Blue');
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		const put = asked.find((a) => a.method === 'PUT');
		expect((put?.body as { version: number }).version).toBe(5);
	});
});

describe('archiving an order', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	function openOne(status: string, archived_at: string | null = null) {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const one = (archived: string | null) => ({
			status: 200,
			body: { ...order(2, status), archived_at: archived }
		});
		const asked = fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1') return one(archived_at);
			if (path === '/orders/o1/archive') return one('2026-12-20T10:00:00Z');
			if (path === '/orders/o1/unarchive') return one(null);
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		return asked;
	}

	it('archives a completed order, and unarchives it', async () => {
		const asked = openOne('completed');
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Archive order' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/orders/o1/archive')).toBe(true));
		await user.click(await screen.findByRole('button', { name: 'Unarchive' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/orders/o1/unarchive')).toBe(true));
		expect(await screen.findByRole('button', { name: 'Archive order' })).toBeTruthy();
	});

	it("can't delete an order, and an order still being made isn't archived", async () => {
		openOne('printing');
		await screen.findByLabelText(/^Notes/);
		expect(screen.queryByRole('button', { name: /Delete order/ })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Archive order' })).toBeNull();
	});
});

describe('telling a customer their order is ready', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
		localStorage.clear();
	});

	function openReady(emails: () => unknown) {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const at = (status: string) => ({
			status: 200,
			body: {
				...order(2, status),
				customer_id: 'c1',
				customer_name: 'Pat Doe',
				delivery_method: 'pickup'
			}
		});
		const asked = fakeServer(({ method, path }) => {
			if (path === '/orders/o1/email') return emails() ?? at('pickup');
			if (path === '/orders/o1/status') return at('pickup');
			if (method === 'GET' && path === '/orders/o1') return at('ready');
			if (path === '/customers/c1')
				return { id: 'c1', name: 'Pat Doe', email: 'pat@example.com', addresses: [] };
			if (path === '/orders/email') return { server_ready: true };
			if (path === '/orders/invoice') return {};
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		return asked;
	}
	const sent = (asked: Asked[]) => asked.filter((a) => a.path === '/orders/o1/email' && a.body);

	it('emails them after it moves on, only when ticked', async () => {
		const asked = openReady(() => null);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('checkbox', { name: /Email pat@example.com that/ }));
		await user.click(screen.getByRole('button', { name: 'Ready for Pickup' }));
		await waitFor(() => expect(sent(asked).length).toBe(1));
		expect(sent(asked)[0].body).toMatchObject({ to: 'pat@example.com', kind: 'pickup' });
		const paths = asked.map((a) => a.path);
		expect(paths.indexOf('/orders/o1/status')).toBeLessThan(paths.lastIndexOf('/orders/o1/email'));
	});

	it('sends nothing unticked', async () => {
		const asked = openReady(() => null);
		await screen.findByRole('checkbox', { name: /Email pat@example.com that/ });
		await userEvent.setup().click(screen.getByRole('button', { name: 'Ready for Pickup' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/orders/o1/status')).toBe(true));
		await screen.findByRole('button', { name: 'Mark Picked Up' });
		expect(sent(asked)).toEqual([]);
	});

	it('says when the email did not go, with the order moved on', async () => {
		openReady(() => refusal(503, 'unavailable', 'The email didn’t go through.'));
		const user = userEvent.setup();
		await user.click(await screen.findByRole('checkbox', { name: /Email pat@example.com that/ }));
		await user.click(screen.getByRole('button', { name: 'Ready for Pickup' }));
		expect(await screen.findByText(/The status is changed, but the email/)).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Mark Picked Up' })).toBeTruthy();
	});
});

describe("a confirmed order's customer details", () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	it('says they are kept, and the button puts the current ones on it', async () => {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const kept = (name: string) => ({
			status: 200,
			body: {
				...order(2, 'confirmed'),
				customer_id: 'c1',
				customer_name: name,
				customer_details: {
					name,
					email: null,
					phone: null,
					address: null,
					copied_at: '2026-12-02T12:00:00Z'
				}
			}
		});
		const asked = fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1') return kept('Ada');
			if (method === 'POST' && path === '/orders/o1/customer-details') return kept('Ada Lovelace');
			if (path === '/customers') return [person('c1', 'Ada')];
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		expect(await screen.findByText(/keeps Ada's details as of/)).toBeTruthy();
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: 'Use their current details' }));
		await waitFor(() =>
			expect(asked.some((a) => a.path === '/orders/o1/customer-details')).toBe(true)
		);
		expect(await screen.findByText(/keeps Ada Lovelace's details as of/)).toBeTruthy();
	});
});

describe("a saved order's customer", () => {
	afterEach(() => {
		session.user = null;
		where.params.id = 'new';
		vi.unstubAllGlobals();
	});

	it('links to their page', async () => {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1')
				return { status: 200, body: { ...order(2, 'confirmed'), customer_id: 'c1' } };
			if (path === '/customers')
				return [
					{
						id: 'c1',
						name: 'Dana',
						email: null,
						phone: null,
						notes: null,
						addresses: [],
						created_at: '2026-12-01T10:00:00Z',
						archived_at: null,
						order_count: 1,
						open_orders: 1,
						last_ordered_on: null,
						spent: {},
						paid: {},
						owed: {}
					}
				];
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		const link = await screen.findByRole('link', { name: "Dana's page ›" });
		expect(link.getAttribute('href')).toBe('/shop/customers/[id]');
	});
});

describe('duplicating an order', () => {
	afterEach(() => {
		session.user = null;
	});

	it('makes a quote from it and opens it', async () => {
		const { goto } = await import('$app/navigation');
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1')
				return { status: 200, body: order(2, 'completed') };
			if (path === '/orders/o1/duplicate')
				return { status: 201, body: { ...order(3, 'quote'), id: 'o9' } };
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'More actions' }));
		await user.click(screen.getByRole('button', { name: 'Duplicate' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/orders/o1/duplicate')).toBe(true)
		);
		await waitFor(() => expect(goto).toHaveBeenCalledWith('/shop/orders/[id]'));
	});
});

describe('the packing slip', () => {
	afterEach(() => {
		session.user = null;
	});

	it('links to the slip of the order, but not of a quote', async () => {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		let status = 'ready';
		fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1')
				return { status: 200, body: order(2, status as never) };
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		const { unmount } = render(Page);
		await userEvent.click(await screen.findByRole('button', { name: 'More actions' }));
		const link = screen.getByRole('link', { name: 'Packing slip' });
		expect(link.getAttribute('href')).toBe('/shop/orders/slips?ids=o1');
		unmount();
		status = 'quote';
		render(Page);
		await screen.findByRole('link', { name: 'Quote' });
		await userEvent.click(screen.getByRole('button', { name: 'More actions' }));
		expect(screen.queryByRole('link', { name: 'Packing slip' })).toBeNull();
	});
});

describe('an item sold from a product', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	it('is filled in, at the price for how many, until you type one', async () => {
		where.params.id = 'new';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method, path }) => {
			if (path === '/products')
				return [
					{
						id: 'p1',
						name: 'Dragon',
						model_id: null,
						model_name: null,
						plates: 1,
						pieces_per_plate: 1,
						currency: 'USD',
						notes: null,
						archived_at: null,
						options: [
							{
								id: 'o1',
								name: 'Blue',
								sku: 'DRG-1',
								filament_id: null,
								price: 12.5,
								quantity_prices: [{ from: 10, price: 10 }]
							}
						]
					}
				];
			if (method === 'POST' && path === '/orders') return saved(1);
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		const user = userEvent.setup();
		await user.type(await screen.findByRole('combobox', { name: 'Product' }), 'drg{Enter}');
		expect((screen.getByLabelText('What') as HTMLInputElement).value).toBe('Dragon, Blue');
		const price = screen.getByLabelText('Price each') as HTMLInputElement;
		const many = screen.getByLabelText('How many');
		expect(price.value).toBe('12.5');
		await user.clear(many);
		await user.type(many, '10');
		expect(price.value).toBe('10');
		await user.clear(price);
		await user.type(price, '9');
		await user.clear(many);
		await user.type(many, '2');
		expect(price.value).toBe('9');
		expect(screen.getByText(/The product's price is \$12.50 each/)).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Use it' }));
		expect(price.value).toBe('12.5');
		await user.click(screen.getByRole('button', { name: 'Add order' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/orders')).toBe(true)
		);
		const sent = asked.find((a) => a.method === 'POST' && a.path === '/orders')!.body as {
			items: unknown[];
		};
		expect(sent.items[0]).toMatchObject({
			product_option_id: 'o1',
			description: 'Dragon, Blue',
			sku: 'DRG-1',
			quantity: 2,
			unit_price: 12.5
		});
	});
});

describe("remembering an Etsy listing's product", () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	const products = [
		{
			id: 'p1',
			name: 'Dragon',
			model_id: null,
			plates: 1,
			currency: 'USD',
			archived_at: null,
			options: [
				{ id: 'o1', name: 'Blue', sku: null, price: 12, quantity_prices: [] },
				{ id: 'o2', name: 'Red', sku: null, price: 13, quantity_prices: [] }
			]
		}
	];
	/** A saved order whose item came from an Etsy listing. */
	function open(item: Record<string, unknown>) {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const one = { status: 200, body: { ...order(1, 'confirmed'), items: [{ ...LINE, ...item }] } };
		const asked = fakeServer(({ path }) => {
			if (path === '/products') return products;
			if (path === '/orders/o1') return one;
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		return asked;
	}
	const LINE = {
		id: 'i1',
		description: 'Dragon, shiny',
		quantity: 1,
		plates: 1,
		unit_price: 9,
		printed: 0,
		plates_printed: 0,
		printed_by_hand: 0,
		prints: [],
		taxable: true,
		from_listing: true,
		product_option_id: null,
		remembered_option_id: null
	};
	const box = () =>
		screen.queryByRole('checkbox', { name: /Use it for this Etsy listing/ }) as HTMLInputElement;
	const sentItem = (asked: { method: string; body: unknown }[]) =>
		(asked.find((a) => a.method === 'PUT')!.body as { items: Record<string, unknown>[] }).items[0];

	it('is offered once a product is picked, and sent when ticked', async () => {
		const asked = open({});
		const user = userEvent.setup();
		const picker = await screen.findByRole('combobox', { name: 'Product' });
		expect(box()).toBeNull();
		await user.type(picker, 'red{Enter}');
		expect(box().checked).toBe(false);
		await user.click(box());
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect(sentItem(asked)).toMatchObject({ product_option_id: 'o2', remember_product: true });
	});

	it('is ticked for the one remembered, and forgets it', async () => {
		const asked = open({ product_option_id: 'o1', remembered_option_id: 'o1' });
		const user = userEvent.setup();
		await waitFor(() => expect(box()?.checked).toBe(true));
		await user.click(box());
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect(sentItem(asked).remember_product).toBe(false);
	});

	it('is not there for an item typed in by hand', async () => {
		open({ from_listing: false, product_option_id: 'o1' });
		await screen.findByRole('combobox', { name: 'Product' });
		expect(box()).toBeNull();
	});
});

describe('saving an item as a product', () => {
	afterEach(() => {
		session.user = null;
		prefs.shop = null;
		vi.unstubAllGlobals();
	});

	function open(answer: (body: unknown) => unknown) {
		where.params.id = 'new';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method, path, body }) => {
			if (method === 'POST' && path === '/products') return answer(body);
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		return asked;
	}

	it('makes the product and sells the item from it', async () => {
		const asked = open(() => ({
			id: 'p1',
			name: 'Dragon',
			model_id: null,
			plates: 1,
			pieces_per_plate: 1,
			currency: 'USD',
			archived_at: null,
			options: [{ id: 'o1', name: null, sku: 'DRG-1', price: 12.5, quantity_prices: [] }]
		}));
		const user = userEvent.setup();
		const what = await screen.findByLabelText('What');
		// Nothing to save until it has a name.
		expect(screen.queryByRole('button', { name: 'Save as product' })).toBeNull();
		await user.type(what, 'Dragon');
		await user.clear(screen.getByLabelText('Price each'));
		await user.type(screen.getByLabelText('Price each'), '12.5');
		await user.click(screen.getByRole('button', { name: 'Save as product' }));
		const picker = (await screen.findByRole('combobox', { name: 'Product' })) as HTMLInputElement;
		expect(picker.value).toBe('Dragon');
		expect(asked.find((a) => a.method === 'POST')!.body).toMatchObject({
			name: 'Dragon',
			options: [{ price: 12.5 }]
		});
		expect(screen.queryByRole('button', { name: 'Save as product' })).toBeNull();
	});

	it('says why it was refused, and keeps the item', async () => {
		open(() => refusal(409, 'conflict', 'The SKU DRG-1 is already on Wyvern.'));
		const user = userEvent.setup();
		await user.type(await screen.findByLabelText('What'), 'Dragon');
		await user.click(screen.getByRole('button', { name: 'Save as product' }));
		expect(await screen.findByText('The SKU DRG-1 is already on Wyvern.')).toBeTruthy();
		expect((screen.getByLabelText('What') as HTMLInputElement).value).toBe('Dragon');
	});

	it('is not offered to a viewer', async () => {
		prefs.shop = { role: 'viewer' } as never;
		open(() => undefined);
		const what = await screen.findByLabelText('What');
		await userEvent.setup().type(what, 'Dragon');
		expect(screen.queryByRole('button', { name: 'Save as product' })).toBeNull();
	});
});

describe("an item's SKU", () => {
	afterEach(() => {
		session.user = null;
		where.params.id = 'new';
		vi.unstubAllGlobals();
	});

	it('shows it, and sends it changed or cleared', async () => {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const line = (sku: string | null) => ({
			id: 'i1',
			description: 'Dragon',
			sku,
			quantity: 1,
			unit_price: 5,
			plates: 1,
			plates_printed: 0,
			printed: 0,
			printed_by_hand: 0,
			prints: [],
			taxable: true
		});
		let sku: string | null = 'DRG-1';
		const asked = fakeServer(({ method, path, body }) => {
			if (method === 'PUT' && path === '/orders/o1')
				sku = (body as { items: { sku: string }[] }).items[0].sku || null;
			if (path === '/orders/o1')
				return { status: 200, body: { ...order(2, 'confirmed'), items: [line(sku)] } };
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		const user = userEvent.setup();
		const field = (await screen.findByLabelText('SKU')) as HTMLInputElement;
		expect(field.value).toBe('DRG-1');
		const sent = () =>
			asked
				.filter((a) => a.method === 'PUT')
				.map((a) => (a.body as { items: { sku: string }[] }).items[0].sku);
		await user.clear(field);
		await user.type(field, 'DRG-2');
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(sent()).toEqual(['DRG-2']));
		const again = (await screen.findByLabelText('SKU')) as HTMLInputElement;
		await user.clear(again);
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(sent()).toEqual(['DRG-2', '']));
	});
});

describe("what's printed, on the items", () => {
	afterEach(() => {
		session.user = null;
		where.params.id = 'new';
		vi.unstubAllGlobals();
	});

	it('marks pieces printed from the item, and leaves the form as it was', async () => {
		where.params.id = 'o1';
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const line = (printed: number) => ({
			id: 'i1',
			description: 'Dragon',
			quantity: 3,
			unit_price: 5,
			plates: 1,
			plates_printed: 0,
			printed,
			printed_by_hand: printed,
			model_id: null,
			filament_id: null,
			filament_name: null,
			color_hex: null,
			taxable: true,
			prints: []
		});
		const with_ = (printed: number) => ({
			status: 200,
			body: { ...order(2, 'printing'), items: [line(printed)], pieces: 3, printed }
		});
		const asked = fakeServer(({ method, path }) => {
			if (method === 'GET' && path === '/orders/o1') return with_(0);
			if (path === '/orders/o1/items/i1/printed') return with_(3);
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		await userEvent.click(await screen.findByRole('checkbox', { name: 'Dragon printed' }));
		await waitFor(() =>
			expect(asked.some((a) => a.path === '/orders/o1/items/i1/printed')).toBe(true)
		);
		// Once, on the item: there's no second list of it.
		expect(await screen.findByText('Everything on this order is printed.')).toBeTruthy();
		expect(screen.getAllByRole('checkbox', { name: 'Dragon printed' })).toHaveLength(1);
		expect(screen.queryByText('Unsaved changes')).toBeNull();
	});
});

describe('the filament an order needs', () => {
	const none = needs;
	afterEach(() => {
		needs = none;
		vi.unstubAllGlobals();
	});

	it('is on a saved order, and not asked for a new one', async () => {
		where.params.id = 'o1';
		needs = {
			...none,
			filaments: [
				{
					filament_id: 'f1',
					name: 'Prusament PLA Black',
					color_hex: null,
					needed_g: 80,
					on_hand_g: 60,
					other_orders_g: 0,
					short_g: 20
				}
			]
		};
		const asked = fakeServer(({ path }) => {
			if (path === '/orders/o1') return { status: 200, body: order(2, 'confirmed') };
			if (path.startsWith('/settings')) return { default_currency: 'USD' };
			return [];
		});
		const { unmount } = render(Page);
		const card = await screen.findByRole('region', { name: 'Filament' });
		expect(within(card).getByText('20 g short')).toBeTruthy();
		unmount();

		asked.length = 0;
		where.params.id = 'new';
		render(Page);
		await screen.findByRole('heading', { name: 'New order' });
		expect(asked.some((a) => a.path.endsWith('/filament'))).toBe(false);
	});
});
