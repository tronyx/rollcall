// @vitest-environment jsdom
// The order page's Invoices sent card: each invoice or quote PDF given out,
// newest first, with who it went to and a link to the copy.
import { render, screen, within } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import OrderDocuments from './OrderDocuments.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

describe('the Invoices sent card', () => {
	it('lists the PDFs given out, with a link to each', async () => {
		fakeServer(({ path }) =>
			path === '/orders/o1/documents'
				? [
						{
							id: 'd2',
							kind: 'invoice',
							number: 12,
							size: 15,
							sent_to: 'pat@example.com',
							actor_name: 'sam',
							created_at: '2026-12-21T10:00:00Z'
						},
						{
							id: 'd1',
							kind: 'quote',
							number: 12,
							size: 15,
							sent_to: null,
							actor_name: 'sam',
							created_at: '2026-12-20T10:00:00Z'
						}
					]
				: []
		);
		render(OrderDocuments, { order: { id: 'o1', version: 2 } as unknown as Order });
		const card = await screen.findByRole('region', { name: 'Invoices sent' });
		const links = await within(card).findAllByRole('link');
		expect(links[0].textContent).toContain('Invoice 12');
		expect(links[0].getAttribute('href')).toBe('/api/orders/o1/documents/d2/file');
		expect(card.textContent).toContain('Emailed to pat@example.com');
		expect(links[1].textContent).toContain('Quote 12');
		expect(card.textContent).toContain('Downloaded');
	});

	it('stays hidden while none were given out', async () => {
		const asked = fakeServer(() => []);
		render(OrderDocuments, { order: { id: 'o1', version: 2 } as unknown as Order });
		await vi.waitFor(() => expect(asked.length).toBe(1));
		expect(screen.queryByRole('region', { name: 'Invoices sent' })).toBeNull();
	});
});
