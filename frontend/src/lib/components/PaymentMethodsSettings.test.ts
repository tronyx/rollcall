// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import PaymentMethodsSettings from './PaymentMethodsSettings.svelte';

afterEach(() => vi.unstubAllGlobals());

it('saves a payment link, showing it with an amount in it, and takes it off', async () => {
	let saved = {
		id: 'm1',
		name: 'PayPal',
		details: null,
		link: null as string | null,
		surcharge_pct: 0,
		surcharge_flat: 0,
		fee_pct: 0,
		fee_flat: 0,
		recommended: false,
		on_invoices: true
	};
	const asked = fakeServer(({ method, body }) => {
		if (method === 'PUT') {
			saved = { ...saved, ...(body as typeof saved) };
			return { status: 200, body: saved };
		}
		return [saved];
	});
	const user = userEvent.setup();
	render(PaymentMethodsSettings, { currency: 'USD' });

	await user.click(await screen.findByRole('button', { name: 'Edit' }));
	const link = 'https://paypal.me/sams/{amount}{currency}';
	await user.click(screen.getByLabelText('Payment link'));
	await user.paste(link);
	expect(screen.getByText('For $25.00: https://paypal.me/sams/25.00USD')).toBeTruthy();
	await user.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByText(link)).toBeTruthy();

	await user.click(screen.getByRole('button', { name: 'Edit' }));
	await user.clear(screen.getByLabelText('Payment link'));
	await user.click(screen.getByRole('button', { name: 'Save' }));
	await screen.findByRole('button', { name: 'Edit' });
	const puts = asked.filter((a) => a.method === 'PUT').map((a) => (a.body as typeof saved).link);
	expect(puts).toEqual([link, '']);
});
