// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';

const api = vi.hoisted(() => ({ shipOrder: vi.fn(async () => ({})) }));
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
		expect(api.shipOrder).toHaveBeenCalledWith('o7', 'USPS', '9400111');
		expect(api.shipOrder).toHaveBeenCalledWith('o8', 'USPS', '9400222');
		expect(ondone).toHaveBeenCalled();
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
