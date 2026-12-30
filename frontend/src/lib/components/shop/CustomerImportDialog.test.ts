// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { NewCustomer } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import CustomerImportDialog from './CustomerImportDialog.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

type Sent = { customers: NewCustomer[]; check: boolean };

async function choose(csv: string) {
	const input = screen.getByLabelText('CSV or JSON file') as HTMLInputElement;
	const file = new File([csv], 'people.csv', { type: 'text/csv' });
	await fireEvent.change(input, { target: { files: [file] } });
}

afterEach(() => vi.unstubAllGlobals());

describe('importing customers from a file', () => {
	it('checks the file, says who is there already, and adds the rest', async () => {
		const asked = fakeServer(() => ({
			created: 1,
			skipped: [{ row: 2, name: 'Lee', on: 'email', customer_id: 'c1' }]
		}));
		const onimported = vi.fn();
		render(CustomerImportDialog, { open: true, onimported });
		await choose('Name,Email\nDana,dana@example.com\nLee,lee@example.com\n');

		// Nothing is saved by looking.
		const add = await screen.findByRole('button', { name: 'Add 1 customer' });
		expect(asked.map((a) => (a.body as Sent).check)).toEqual([true]);
		expect(screen.getByText(/1 is already there and will be left out/)).toBeTruthy();
		expect(screen.getByText(/Lee/, { selector: 'li' })).toBeTruthy();
		expect(onimported).not.toHaveBeenCalled();

		await fireEvent.click(add);
		expect(await screen.findByText('Added 1 customer.')).toBeTruthy();
		const sent = asked.at(-1)!.body as Sent;
		expect(sent.check).toBe(false);
		expect(sent.customers.map((c) => c.name)).toEqual(['Dana', 'Lee']);
		expect(onimported).toHaveBeenCalledOnce();
	});

	it('checks again when a column is matched by hand', async () => {
		const asked = fakeServer(() => ({ created: 1, skipped: [] }));
		render(CustomerImportDialog, { open: true });
		await choose('Who,Email\nDana,dana@example.com\n');
		await screen.findByRole('button', { name: 'Add 1 customer' });
		await fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Who' } });
		await waitFor(() => expect(asked).toHaveLength(2));
		expect((asked[1].body as Sent).customers[0].name).toBe('Dana');
	});

	it('says what is wrong, and adds no one', async () => {
		fakeServer(() => refusal(400, 'bad_request', 'customer 1 (Dana): a tag is too long'));
		render(CustomerImportDialog, { open: true });
		await choose('Name\nDana\n');
		expect(await screen.findByText(/customer 1 \(Dana\): a tag is too long/)).toBeTruthy();
		const add = screen.getByRole('button', { name: /^Add/ }) as HTMLButtonElement;
		expect(add.disabled).toBe(true);
	});

	it('says so when no row has a name', async () => {
		const asked = fakeServer(() => ({ created: 0, skipped: [] }));
		render(CustomerImportDialog, { open: true });
		await choose('Color\nBlue\n');
		expect(await screen.findByText(/No row has a name, a company or an email/)).toBeTruthy();
		expect(asked).toHaveLength(0);
	});
});
