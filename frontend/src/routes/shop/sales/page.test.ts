// @vitest-environment jsdom
// The Sales report leaves tax out once the shop works tax out.
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

const label = () => document.querySelector('.stat-label')?.textContent;
const today = new Date().toISOString().slice(0, 10);
const order = {
	id: 'o1',
	number: 1,
	status: 'completed',
	currency: 'USD',
	ordered_on: today,
	created_at: `${today}T12:00:00Z`,
	items: [],
	pieces: 1,
	subtotal: 30,
	discount: 0,
	shipping: 0,
	tax: 3,
	total: 33,
	before_tax: 30,
	net_total: 33,
	credits: [],
	balance: 0,
	profit: null
};

function serve(enabled: boolean) {
	fakeServer(({ path }) => ({
		status: 200,
		body: path.startsWith('/orders/tax') ? { enabled } : path.startsWith('/orders') ? [order] : []
	}));
}

describe('the Sales report', () => {
	it('leaves tax out once tax is worked out, and puts it back when asked', async () => {
		serve(true);
		render(Page);
		await waitFor(() => expect(label()).toBe('Sold, before tax'));
		expect(screen.getAllByText('$30.00').length).toBeGreaterThan(0);
		await userEvent.click(screen.getByLabelText(/Without tax/));
		await waitFor(() => expect(label()).toBe('Sold'));
		expect(screen.getAllByText('$33.00').length).toBeGreaterThan(0);
	});

	it('counts tax in while tax is off', async () => {
		serve(false);
		render(Page);
		await waitFor(() => expect(label()).toBe('Sold'));
		expect((screen.getByLabelText(/Without tax/) as HTMLInputElement).checked).toBe(false);
	});
});
