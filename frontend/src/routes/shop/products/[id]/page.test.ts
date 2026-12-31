// @vitest-environment jsdom
// A product's page: its options, SKUs and quantity prices, added, changed,
// archived and deleted.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { session } from '#lib/state/session.svelte.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Page from './+page.svelte';

const where = vi.hoisted(() => ({ params: { id: 'new' } }));
vi.mock('$app/state', () => ({ page: where }));
vi.mock('$app/paths', () => ({
	resolve: (p: string, params: Record<string, string> = {}) =>
		p.replace(/\[(\w+)\]/g, (_, k) => params[k]),
	asset: (p: string) => p
}));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));

const dragon = (version = 1, over: Record<string, unknown> = {}) => ({
	id: 'p1',
	name: 'Dragon',
	model_id: 'm1',
	model_name: 'Articulated dragon',
	plates: 1,
	pieces_per_plate: 6,
	currency: 'USD',
	notes: null,
	archived_at: null,
	order_count: 0,
	version,
	options: [
		{
			id: 'o1',
			name: 'Blue',
			sku: 'DRG-1',
			filament_id: null,
			filament_name: null,
			color_hex: null,
			price: 12.5,
			quantity_prices: [{ from: 10, price: 10 }],
			stock: 4
		}
	],
	...over
});

describe("a product's page", () => {
	afterEach(() => {
		session.user = null;
		prefs.shop = null;
		where.params.id = 'new';
		vi.mocked(goto).mockReset();
		history.replaceState(null, '', '/');
		vi.unstubAllGlobals();
	});

	function open(id: string, answer: (method: string, path: string) => unknown = () => undefined) {
		where.params.id = id;
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		const asked = fakeServer(({ method, path }) => {
			const got = answer(method, path);
			if (got !== undefined) return got;
			if (path === '/products/p1' || (method === 'POST' && path === '/products')) return dragon();
			if (path.startsWith('/settings')) return { default_currency: 'EUR' };
			if (path === '/models/m2') return { id: 'm2', files: [{ plates: [{}, {}] }] };
			if (path.startsWith('/models'))
				return [
					{ id: 'm1', name: 'Articulated dragon' },
					{ id: 'm2', name: 'Two-part lamp' }
				];
			return [];
		});
		render(Page);
		return asked;
	}
	const sent = (asked: { method: string; body: unknown }[], method: string) =>
		asked.filter((a) => a.method === method).map((a) => a.body as Record<string, never>);
	const options = () => screen.getAllByRole('group', { name: /^Option \d/ });

	it('adds one with two options and a quantity price', async () => {
		const asked = open('new');
		const user = userEvent.setup();
		await user.type(await screen.findByLabelText(/^Name/), 'Dragon');
		await user.type(screen.getByLabelText('Packaging per piece'), '0.75');
		await user.type(screen.getByLabelText('Your minutes per piece'), '2.5');
		const [first] = options();
		await user.type(within(first).getByLabelText('Option'), 'Blue');
		await user.type(within(first).getByLabelText('SKU'), 'DRG-1');
		await user.type(within(first).getByLabelText('Price'), '12.5');
		await user.click(within(first).getByRole('button', { name: '+ Quantity price' }));
		await user.clear(within(first).getByLabelText('From'));
		await user.type(within(first).getByLabelText('From'), '10');
		await user.type(within(first).getByLabelText('each'), '10');
		await user.click(screen.getByRole('button', { name: '+ Add option' }));
		const second = options()[1];
		// A new option starts at the last one's price.
		expect((within(second).getByLabelText('Price') as HTMLInputElement).value).toBe('12.5');
		await user.type(within(second).getByLabelText('Option'), 'Red');
		await user.click(screen.getByRole('button', { name: 'Add product' }));
		await waitFor(() => expect(goto).toHaveBeenCalled());
		expect(vi.mocked(goto).mock.calls[0][0]).toBe('/shop/products/p1');
		const [body] = sent(asked, 'POST');
		expect(body).toMatchObject({ name: 'Dragon', currency: 'EUR', plates: 1, pieces_per_plate: 1 });
		expect(body).toMatchObject({ packaging: 0.75, labor_minutes: 2.5 });
		expect(body.options).toEqual([
			{
				id: null,
				name: 'Blue',
				sku: 'DRG-1',
				filament_id: null,
				price: 12.5,
				quantity_prices: [{ from: 10, price: 10 }]
			},
			{
				id: null,
				name: 'Red',
				sku: null,
				filament_id: null,
				price: 12.5,
				quantity_prices: []
			}
		]);
	});

	it('takes how many plates from the model, and then one piece per plate', async () => {
		open('p1');
		const user = userEvent.setup();
		const pieces = (await screen.findByLabelText('Pieces per plate')) as HTMLInputElement;
		expect(pieces.value).toBe('6');
		await user.selectOptions(screen.getByLabelText('Model'), 'm2');
		await waitFor(() =>
			expect((screen.getByLabelText('Plates per piece') as HTMLInputElement).value).toBe('2')
		);
		expect(pieces.value).toBe('1');
		expect(pieces.disabled).toBe(true);
	});

	it('gives every option the same quantity prices with one press', async () => {
		const [blue] = dragon().options;
		const two = dragon(1, {
			options: [blue, { ...blue, id: 'o2', name: 'Red', sku: null, quantity_prices: [] }]
		});
		const asked = open('p1', (_, path) => (path === '/products/p1' ? two : undefined));
		const user = userEvent.setup();
		await screen.findByDisplayValue('DRG-1');
		await user.click(within(options()[0]).getByRole('button', { name: 'Use for every option' }));
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(sent(asked, 'PUT')).toHaveLength(1));
		const saved = sent(asked, 'PUT')[0].options as { quantity_prices: unknown }[];
		expect(saved.map((o) => o.quantity_prices)).toEqual([
			[{ from: 10, price: 10 }],
			[{ from: 10, price: 10 }]
		]);
	});

	it('says when it changed meanwhile, and Reload shows it as it is', async () => {
		let version = 1;
		const asked = open('p1', (method, path) => {
			if (path !== '/products/p1') return undefined;
			if (method === 'PUT')
				return refusal(409, 'conflict', 'This product changed after you opened it.');
			return dragon(version, version > 1 ? { name: 'Big dragon' } : {});
		});
		const user = userEvent.setup();
		await user.type(await screen.findByLabelText(/^Notes/), 'Wash it');
		version = 2;
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		expect(await screen.findByText(/changed after you opened it/)).toBeTruthy();
		expect(sent(asked, 'PUT')[0].version).toBe(1);
		await user.click(screen.getByRole('button', { name: 'Reload' }));
		expect(await screen.findByDisplayValue('Big dragon')).toBeTruthy();
	});

	it('keeps the form when a SKU is taken, with nothing to reload', async () => {
		open('p1', (method) =>
			method === 'PUT' ? refusal(409, 'conflict', 'TWR-1 is already the SKU of Tower.') : undefined
		);
		const user = userEvent.setup();
		const sku = await screen.findByLabelText('SKU');
		await user.clear(sku);
		await user.type(sku, 'TWR-1');
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		expect(await screen.findByText(/already the SKU of Tower/)).toBeTruthy();
		expect(screen.getByDisplayValue('TWR-1')).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Reload' })).toBeNull();
	});

	it('is archived, or deleted after asking', async () => {
		const asked = open('p1', (method, path) => {
			if (path === '/products/p1/archive')
				return dragon(2, { archived_at: '2026-12-20T10:00:00Z' });
			if (method === 'DELETE') return { status: 204 };
		});
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Archive' }));
		expect(await screen.findByRole('button', { name: 'Unarchive' })).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Delete' }));
		expect(asked.some((a) => a.method === 'DELETE')).toBe(false);
		const ask = screen.getByRole('group', { name: /Delete Dragon/ });
		await user.click(within(ask).getByRole('button', { name: 'Delete' }));
		await waitFor(() => expect(goto).toHaveBeenCalledWith('/shop/products'));
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/products/p1')).toBe(true);
	});

	it('starts from what the price calculator worked out', async () => {
		history.replaceState(null, '', '/shop/products/new?name=Dragon&model=m1&pieces=6&price=4.5');
		const asked = open('new');
		expect(((await screen.findByLabelText(/^Name/)) as HTMLInputElement).value).toBe('Dragon');
		await userEvent.setup().click(screen.getByRole('button', { name: 'Add product' }));
		await waitFor(() => expect(sent(asked, 'POST')).toHaveLength(1));
		expect(sent(asked, 'POST')[0]).toMatchObject({
			name: 'Dragon',
			model_id: 'm1',
			pieces_per_plate: 6,
			currency: 'EUR',
			options: [{ price: 4.5 }]
		});
	});

	it('is only archived once an order has it', async () => {
		open('p1', (_, path) => (path === '/products/p1' ? dragon(1, { order_count: 2 }) : undefined));
		expect(await screen.findByText('In 2 orders')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Archive' })).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
	});

	it('only shows it to a viewer', async () => {
		prefs.shop = { owner_id: 'u2', owner_name: 'alice', role: 'viewer' };
		open('p1');
		const name = (await screen.findByLabelText(/^Name/)) as HTMLInputElement;
		expect(name.matches(':disabled')).toBe(true);
		for (const b of ['Save changes', 'Archive', 'Delete', '+ Add option'])
			expect(screen.queryByRole('button', { name: b }), b).toBeNull();
	});

	it("says when it isn't there", async () => {
		open('p1', (_, path) =>
			path === '/products/p1' ? refusal(404, 'not_found', 'product not found') : undefined
		);
		expect(await screen.findByText("This product isn't here")).toBeTruthy();
	});

	it("sets an option's stock by itself, leaving the form as typed", async () => {
		const asked = open('p1', (method, path) => {
			if (method !== 'PUT' || path !== '/products/p1/options/o1/stock') return undefined;
			const p = dragon();
			return { ...p, options: [{ ...p.options[0], stock: 7 }] };
		});
		const user = userEvent.setup();
		const box = (await screen.findByLabelText('In stock')) as HTMLInputElement;
		expect(box.value).toBe('4');
		await user.type(screen.getByLabelText(/^Name/), ' XL');
		await user.clear(box);
		await user.type(box, '7');
		await user.tab();
		await waitFor(() => expect(sent(asked, 'PUT')).toEqual([{ pieces: 7 }]));
		await waitFor(() => expect(box.disabled).toBe(false));
		expect(box.value).toBe('7');
		expect((screen.getByLabelText(/^Name/) as HTMLInputElement).value).toBe('Dragon XL');
	});
});
