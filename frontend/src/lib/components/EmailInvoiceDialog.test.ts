// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import EmailInvoiceDialog from './EmailInvoiceDialog.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('#lib/util/invoicePdf.ts', async (original) => ({
	...(await original<typeof import('#lib/util/invoicePdf.ts')>()),
	invoicePdf: async () => ({}),
	pdfBase64: () => 'JVBERi0xLjQKJSVFT0YK'
}));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
};

const order = {
	id: 'o1',
	number: 12,
	invoice_number: 7,
	customer_id: 'c1',
	status: 'shipped',
	currency: 'USD',
	total: 35,
	balance: 15,
	payment_due_on: '2026-12-20'
} as Order;

it('opens a reminder ready written, and sends it only when asked', async () => {
	const asked = fakeServer(({ method, path }) => {
		if (method === 'POST') return { status: 200, body: order };
		if (path === '/customers/c1') return { id: 'c1', name: 'Pat Doe', email: 'pat@example.com' };
		if (path === '/orders/email') return { server_ready: true, sent_from: 'shop@example.com' };
		return path === '/payment-methods' ? [] : {};
	});
	const onsent = vi.fn();
	render(EmailInvoiceDialog, { open: true, order, about: 'reminder', onsent });
	const subject = (await screen.findByLabelText('Subject *')) as HTMLInputElement;
	expect(subject.value).toBe('Reminder: invoice 7');
	const message = screen.getByLabelText('Message') as HTMLTextAreaElement;
	expect(message.value).toContain('Hi Pat,');
	expect(message.value).toContain('$15.00 is still to pay');
	expect(message.value).toContain('Dec 20, 2026');
	expect(asked.some((a) => a.method === 'POST')).toBe(false);
	await userEvent.click(screen.getByRole('button', { name: 'Send' }));
	await waitFor(() => expect(onsent).toHaveBeenCalled());
	expect(asked.at(-1)?.body).toMatchObject({ to: 'pat@example.com', kind: 'reminder' });
});
