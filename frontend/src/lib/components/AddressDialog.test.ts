// @vitest-environment jsdom
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import AddressDialog from './AddressDialog.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};
Element.prototype.scrollIntoView = () => {};

const home = {
	id: 'a1',
	customer_id: 'c1',
	label: 'Home',
	recipient: null,
	line1: '4 High St',
	line2: null,
	city: 'Leeds',
	region: null,
	postal_code: null,
	country: 'United Kingdom',
	country_code: 'GB',
	ships_default: true,
	bills_default: true
};
const customer = { id: 'c1', name: 'Robin', addresses: [home] };

describe('the address pop-up', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('picks a country by typing, and names its parts as that country does', async () => {
		const asked = fakeServer(() => ({ ...customer, addresses: [home] }));
		render(AddressDialog, { open: true, customer, address: home });
		const user = userEvent.setup();
		expect(screen.getByLabelText('Postcode')).toBeTruthy();
		const field = screen.getByRole('combobox', { name: 'Country' });
		expect((field as HTMLInputElement).value).toBe('United Kingdom');
		await user.click(field);
		await user.type(field, 'united st');
		await user.click(
			within(screen.getByRole('listbox', { name: 'Country' })).getByText('United States')
		);
		expect(screen.getByLabelText('ZIP code')).toBeTruthy();
		expect(screen.getByLabelText('State')).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Save' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		const sent = asked.find((a) => a.method === 'PUT')!.body as Record<string, unknown>;
		expect(sent.country_code).toBe('US');
		expect(sent.country).toBe('United States');
	});

	it('makes a new address where orders ship by default', async () => {
		const asked = fakeServer(() => customer);
		render(AddressDialog, { open: true, customer });
		const user = userEvent.setup();
		await user.type(screen.getByLabelText(/^Name it/), 'Work');
		await user.type(screen.getByLabelText(/^Street address/), '9 Dock Rd');
		const ships = screen.getByRole('checkbox', { name: 'Orders ship here by default' });
		expect((ships as HTMLInputElement).checked).toBe(false);
		await user.click(ships);
		await user.click(screen.getByRole('button', { name: 'Add address' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'POST')).toBe(true));
		const sent = asked.find((a) => a.method === 'POST')!.body as Record<string, unknown>;
		expect(sent.ships_default).toBe(true);
		expect(sent.bills_default).toBeUndefined();
	});
});
