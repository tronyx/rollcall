// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';

const api = vi.hoisted(() => ({
	shipOrder: vi.fn(async () => ({})),
	emailInvoice: vi.fn(async () => ({})),
	invoiceSettings: vi.fn(async () => ({})),
	paymentMethods: vi.fn(async () => []),
	invoiceEmailSettings: vi.fn(async () => ({ server_ready: true })),
	customer: vi.fn(async (id: string) => ({
		id,
		name: `Pat ${id}`,
		email: id === 'c9' ? null : `${id}@example.com`
	}))
}));
vi.mock('#lib/api/client.ts', async (original) => ({
	...(await original<typeof import('#lib/api/client.ts')>()),
	api
}));
const { default: Ship } = await import('./ShipSeveral.svelte');

const order = (n: number, carrier: string | null = null) =>
	({
		id: `o${n}`,
		number: n,
		customer_name: `Customer ${n}`,
		carrier,
		tracking: null,
		customer_details: {
			name: `Customer ${n}`,
			company: null,
			address: {
				recipient: null,
				line1: `${n} Elm Road`,
				line2: null,
				city: 'Austin',
				region: 'TX',
				postal_code: '78701',
				country: null
			}
		}
	}) as unknown as Order;

describe('shipping several orders', () => {
	it('takes a carrier for all and a tracking number each, Enter moving on', async () => {
		const ondone = vi.fn();
		const onclose = vi.fn();
		render(Ship, { orders: [order(7, 'USPS'), order(8)], ondone, onclose });
		const user = userEvent.setup();
		expect((screen.getByLabelText('Carrier, for all') as HTMLInputElement).value).toBe('USPS');
		await user.click(screen.getByLabelText('Tracking number for #7'));
		// As a scanner types: the number, then Enter.
		await user.keyboard('9400111{Enter}');
		expect(document.activeElement).toBe(screen.getByLabelText('Tracking number for #8'));
		await user.keyboard('9400222{Enter}');
		expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Mark 2 shipped' }));
		expect(api.shipOrder).not.toHaveBeenCalled();
		await user.click(screen.getByRole('button', { name: 'Mark 2 shipped' }));
		expect(api.shipOrder).toHaveBeenCalledWith('o7', 'USPS', '9400111', undefined);
		expect(api.shipOrder).toHaveBeenCalledWith('o8', 'USPS', '9400222', undefined);
		expect(ondone).toHaveBeenCalled();
		expect(onclose).toHaveBeenCalled();
	});

	it('tells the customers it can, only when ticked, with the tracking typed here', async () => {
		localStorage.clear();
		api.emailInvoice.mockClear();
		const at = (n: number, over: object = {}) =>
			({
				...order(n),
				customer_id: `c${n}`,
				delivery_method: 'ship',
				currency: 'USD',
				total: 20,
				balance: 0,
				...over
			}) as Order;
		const ondone = vi.fn();
		render(Ship, {
			orders: [at(7), at(8, { source: 'Etsy' }), at(9)],
			ondone,
			onclose: () => {}
		});
		const user = userEvent.setup();
		const tick = (await screen.findByRole('checkbox', {
			name: /Email 1 customer/
		})) as HTMLInputElement;
		expect(tick.checked).toBe(false);
		expect(screen.getByText(/#8: Etsy tells its buyers itself; #9: no email address/)).toBeTruthy();
		await user.type(screen.getByLabelText('Tracking number for #7'), '9400111');
		await user.click(tick);
		await user.click(screen.getByRole('button', { name: 'See the email' }));
		expect(screen.getByText(/Tracking number: 9400111/)).toBeTruthy();
		api.emailInvoice.mockRejectedValueOnce(new Error('no'));
		await user.click(screen.getByRole('button', { name: 'Mark 3 shipped' }));
		expect(api.emailInvoice).toHaveBeenCalledTimes(1);
		expect(api.emailInvoice).toHaveBeenCalledWith(
			'o7',
			expect.objectContaining({ to: 'c7@example.com', kind: 'shipped' })
		);
		expect(ondone).toHaveBeenCalledWith(expect.stringMatching(/the email for #7 didn’t go/));
	});

	it('gives each order its own label’s carrier, number and cost', async () => {
		api.shipOrder.mockClear();
		const at = (n: number, over: object = {}) =>
			({ ...order(n), currency: 'USD', postage: null, ...over }) as Order;
		const onclose = vi.fn();
		render(Ship, {
			orders: [at(7), at(8, { postage: 4 })],
			labels: {
				o7: { carrier: 'UPS', tracking: '1Z7', postage: 6.26 },
				o8: { carrier: 'USPS', tracking: '9408', postage: 5 }
			},
			ondone: () => {},
			onclose
		});
		const user = userEvent.setup();
		expect(screen.queryByLabelText('Carrier, for all')).toBeNull();
		expect(screen.queryByText(/Buy labels/)).toBeNull();
		expect(screen.getByText(/Postage you paid: \$6\.26/)).toBeTruthy();
		expect(screen.getByText(/Keeps its postage of \$4\.00/)).toBeTruthy();
		await user.type(screen.getByLabelText('Carrier for #8'), ' Ground');
		// The second one fails: only it is left, and tried again.
		api.shipOrder.mockResolvedValueOnce({}).mockRejectedValueOnce(new Error('no'));
		await user.click(screen.getByRole('button', { name: 'Mark 2 shipped' }));
		expect(api.shipOrder).toHaveBeenNthCalledWith(1, 'o7', 'UPS', '1Z7', 6.26);
		expect(screen.getByRole('alert').textContent).toMatch(/1 shipped, then #8 wasn’t/);
		expect(onclose).not.toHaveBeenCalled();
		await user.click(screen.getByRole('button', { name: 'Mark 1 shipped' }));
		expect(api.shipOrder).toHaveBeenCalledTimes(3);
		expect(api.shipOrder).toHaveBeenLastCalledWith('o8', 'USPS Ground', '9408', 5);
		expect(onclose).toHaveBeenCalled();
	});

	it('copies an address for the label', async () => {
		const user = userEvent.setup();
		const writeText = vi.fn(async () => {});
		Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
		render(Ship, { orders: [order(7)], ondone: () => {}, onclose: () => {} });
		await user.click(screen.getByRole('button', { name: 'Copy address' }));
		expect(writeText).toHaveBeenCalledWith('Customer 7\n7 Elm Road\nAustin, TX 78701');
		expect(screen.getByRole('button', { name: 'Copied' })).toBeTruthy();
	});
});
