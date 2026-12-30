// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ImportOrder } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import OrderImportDialog from './OrderImportDialog.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

type Sent = { source: string; orders: ImportOrder[]; check: boolean };

async function choose(csv: string) {
	const input = screen.getByLabelText('CSV or JSON file') as HTMLInputElement;
	const file = new File([csv], 'orders.csv', { type: 'text/csv' });
	await fireEvent.change(input, { target: { files: [file] } });
}

const sayFrom = async (name: string) => {
	await fireEvent.input(screen.getByLabelText(/Where they're from/), { target: { value: name } });
	await fireEvent.change(screen.getByLabelText(/Where they're from/), { target: { value: name } });
};
const addButton = () => screen.getByRole('button', { name: /^Add/ }) as HTMLButtonElement;

const TWO = 'Order number,Customer,Item,Price\n1,Dana,Vase,5\n2,Lee,Lamp,7\n';

afterEach(() => vi.unstubAllGlobals());

describe('importing orders from a file', () => {
	it('asks where they are from, checks, then adds the ones not there', async () => {
		const asked = fakeServer(() => ({
			created: 1,
			new_customers: 1,
			skipped: [{ row: 2, number: '2', order_id: 'o1' }]
		}));
		const onimported = vi.fn();
		render(OrderImportDialog, { open: true, onimported });
		await choose(TWO);
		expect(await screen.findByText('Say where the orders are from to go on.')).toBeTruthy();
		expect(asked).toHaveLength(0);

		await sayFrom('Square');
		const add = await screen.findByRole('button', { name: 'Add 1 order' });
		expect(asked.map((a) => (a.body as Sent).check)).toEqual([true]);
		expect(screen.getByText(/1 is already there and will be left out/)).toBeTruthy();
		expect(screen.getByText('1 new customer will be added with them.')).toBeTruthy();
		expect(onimported).not.toHaveBeenCalled();

		await fireEvent.click(add);
		expect(await screen.findByText('Added 1 order and 1 customer.')).toBeTruthy();
		const sent = asked.at(-1)!.body as Sent;
		expect(sent).toMatchObject({ source: 'Square', check: false });
		expect(sent.orders.map((o) => o.number)).toEqual(['1', '2']);
		expect(onimported).toHaveBeenCalledOnce();
	});

	it('adds nothing while something in the file cannot be read', async () => {
		const asked = fakeServer(() => ({ created: 2, new_customers: 0, skipped: [] }));
		render(OrderImportDialog, { open: true });
		await choose('Order number,Item,Price\n1,Vase,5\n2,Lamp,lots\n');
		await sayFrom('Square');
		expect(await screen.findByText('2: “lots” isn’t an amount')).toBeTruthy();
		expect(addButton().disabled).toBe(true);
		expect(asked).toHaveLength(0);
	});

	it('asks which way round the dates are when they could be either', async () => {
		const asked = fakeServer(() => ({ created: 1, new_customers: 0, skipped: [] }));
		render(OrderImportDialog, { open: true });
		await choose('Order number,Order date,Item\n1,02/10/2026,Vase\n');
		await sayFrom('Square');
		await waitFor(() => expect(asked).toHaveLength(1));
		await fireEvent.change(screen.getByLabelText('Dates like 02/10/2026 are'), {
			target: { value: 'day' }
		});
		await waitFor(() => expect(asked).toHaveLength(2));
		const day = (i: number) => (asked[i].body as Sent).orders[0].ordered_on;
		expect([day(0), day(1)]).toEqual(['2026-02-10', '2026-10-02']);
	});

	it('uses the status chosen for orders whose file has none', async () => {
		const asked = fakeServer(() => ({ created: 2, new_customers: 0, skipped: [] }));
		render(OrderImportDialog, { open: true });
		await choose(TWO);
		await sayFrom('Square');
		await fireEvent.change(screen.getByLabelText("Status when the file doesn't say"), {
			target: { value: 'completed' }
		});
		await waitFor(() => expect(asked).toHaveLength(2));
		expect((asked[1].body as Sent).orders.map((o) => o.status)).toEqual(['completed', 'completed']);
	});

	it('says what the server found wrong, and adds none', async () => {
		fakeServer(() => refusal(400, 'bad_request', 'order 2 (2): the discount is too much'));
		render(OrderImportDialog, { open: true });
		await choose(TWO);
		await sayFrom('Square');
		expect(await screen.findByText(/order 2 \(2\): the discount is too much/)).toBeTruthy();
		expect(addButton().disabled).toBe(true);
	});
});
