// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { xlsx } from '#lib/testing/xlsx.ts';

const order = (n: number, name: string, over: object = {}) =>
	({
		id: `o${n}`,
		number: n,
		status: 'ready',
		delivery_method: 'ship',
		currency: 'USD',
		ordered_on: '2026-12-01',
		tracking: null,
		customer_name: name,
		customer_details: { name, company: null, address: { recipient: null, postal_code: '78701' } },
		...over
	}) as unknown as Order;

const api = vi.hoisted(() => ({ orders: vi.fn() }));
vi.mock('#lib/api/client.ts', async (original) => ({
	...(await original<typeof import('#lib/api/client.ts')>()),
	api
}));
const { default: AddTracking } = await import('./AddTracking.svelte');

const HEAD = ['Recipient', 'Tracking Number', 'Cost', 'Zipcode', 'Carrier'];
const file = (name: string, tracking: string) =>
	new File([xlsx([HEAD, [name, tracking, 6.26, 78701, 'UPS']])], `${name}.xlsx`);
const pick = (files: File[]) =>
	userEvent.setup().upload(screen.getByLabelText('Files from Pirate Ship'), files);

describe('adding tracking from Pirate Ship’s files', () => {
	beforeEach(() => {
		HTMLDialogElement.prototype.showModal = function () {
			this.open = true;
		};
		HTMLDialogElement.prototype.close = function () {
			this.open = false;
		};
		api.orders.mockReset();
		api.orders.mockResolvedValue([
			order(7, 'Ann'),
			order(8, 'Bo'),
			order(9, 'Bo'),
			order(5, 'Cy', { status: 'shipped', tracking: '1Z5' })
		]);
	});

	it('goes straight on when every label has its order', async () => {
		const onready = vi.fn();
		render(AddTracking, { open: true, onready });
		await pick([file('Ann', '1Z7')]);
		await waitFor(() => expect(onready).toHaveBeenCalled());
		const [orders, labels] = onready.mock.calls[0];
		expect(orders.map((o: Order) => o.id)).toEqual(['o7']);
		expect(labels).toEqual({ o7: { carrier: 'UPS', tracking: '1Z7', postage: 6.26 } });
	});

	it('asks which order when two fit, and says what shipped already', async () => {
		const onready = vi.fn();
		render(AddTracking, { open: true, onready });
		await pick([file('Ann', '1Z7'), file('Bo', '1Z8'), file('Cy', '1Z5')]);
		expect(await screen.findByText('2 orders fit: #8, #9.')).toBeTruthy();
		expect(screen.getByText('Shipped already')).toBeTruthy();
		expect(onready).not.toHaveBeenCalled();
		const user = userEvent.setup();
		await user.selectOptions(screen.getByLabelText('Order for Bo, 78701, 1Z8'), 'o9');
		await user.click(screen.getByRole('button', { name: 'Go on with 2 orders' }));
		expect(onready.mock.calls[0][0].map((o: Order) => o.id)).toEqual(['o7', 'o9']);
	});

	it('names the file it can’t read', async () => {
		render(AddTracking, { open: true, onready: () => {} });
		await pick([new File(['nonsense'], 'photo.xlsx')]);
		expect((await screen.findByRole('alert')).textContent).toMatch(/^photo\.xlsx: /);
		expect(api.orders).not.toHaveBeenCalled();
	});
});
