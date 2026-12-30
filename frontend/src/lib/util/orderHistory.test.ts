import { describe, expect, it } from 'vitest';
import type { HistoryEntry } from '#lib/api/types.ts';
import { describeEntry, whoMade } from './orderHistory.ts';

function entry(over: Partial<HistoryEntry>): HistoryEntry {
	return {
		at: '2026-12-20T10:00:00Z',
		actor_id: 'u1',
		actor_name: 'sam',
		via: null,
		entity: 'order',
		entity_id: 'o1',
		order_id: 'o1',
		action: 'changed',
		changes: {},
		...over
	};
}

describe('describeEntry', () => {
	it('says what happened to the customer’s link', () => {
		const e = (action: string, changes = {}) =>
			describeEntry(entry({ entity: 'quote_link', action, changes }), 'USD');
		expect(e('accepted', { name: [null, 'Pat Doe'] })).toEqual({
			title: 'Quote accepted',
			lines: ['By Pat Doe']
		});
		expect(e('cancelled').title).toBe('Customer’s link stopped');
		const made = e('created', { expires_at: [null, '2027-01-29T10:00:00Z'] });
		expect(made.title).toBe('Link made for the customer');
		expect(made.lines[0]).toMatch(/^Works until Jan 29, 2027/);
	});

	it("says how an order's tax changed", () => {
		const d = describeEntry(
			entry({
				changes: {
					tax: [1.9, 3],
					tax_mode: ['rate', 'manual'],
					tax_included: [0, 2],
					tax_rate: ['Austin, TX 8.25%', 'Austin, TX 8.5%']
				}
			}),
			'USD'
		);
		expect(d.lines).toEqual([
			'Tax: $1.90 → $3.00',
			'Tax set by: Rate → Typed',
			'Tax in prices: $0.00 → $2.00',
			'Tax rate: Austin, TX 8.25% → Austin, TX 8.5%'
		]);
	});
	it('says what an order cost', () => {
		const d = describeEntry(
			entry({
				changes: {
					costs: [
						[],
						[
							{ label: 'Box', amount: 1 },
							{ label: 'Ribbon', amount: 6 }
						]
					],
					postage: [null, 4.5],
					labor_minutes: [null, 25],
					labor_rate: [null, 20]
				}
			}),
			'USD'
		);
		expect(d.lines).toEqual([
			'Costs: none → Box $1.00, Ribbon $6.00',
			'Postage: $4.50',
			'Minutes of your time: 25',
			'Your time, per hour: $20.00'
		]);
	});
	it("says a payment's fee, and a corrected one", () => {
		const payment = { entity: 'payment', entity_id: 'p1' };
		const made = { kind: [null, 'payment'], amount: [null, 25], fee: [null, 1.03] };
		expect(describeEntry(entry({ ...payment, action: 'created', changes: made }), 'USD')).toEqual({
			title: 'Payment',
			lines: ['$25.00', 'Fee: $1.03']
		});
		const fixed = { fee: [1.03, null], amount: [25, 25] };
		expect(describeEntry(entry({ ...payment, changes: fixed }), 'USD')).toEqual({
			title: 'Payment fee changed',
			lines: ['$1.03 → not known, on $25.00']
		});
	});
	it('says what changed on an order, field by field', () => {
		const d = describeEntry(
			entry({
				changes: {
					notes: [null, 'Blue'],
					shipping: [5, 7.5],
					due_date: ['2026-12-01', null],
					delivery_method: ['ship', 'pickup']
				}
			}),
			'USD'
		);
		expect(d.title).toBe('Changed');
		expect(d.lines).toEqual([
			'Notes: Blue',
			'Shipping: $5.00 → $7.50',
			'Due: Dec 1, 2026 → none',
			'Delivery: Ship → Pickup'
		]);
	});

	it('counts the items rather than listing them', () => {
		const one = { description: 'Vase', quantity: 1, unit_price: 10 };
		const d = describeEntry(
			entry({ changes: { items: [[one], [one, { ...one, description: 'Cup' }]] } }),
			'USD'
		);
		expect(d.lines).toEqual(['Items: 1 → 2']);
		const same = describeEntry(
			entry({ changes: { items: [[one], [{ ...one, unit_price: 12 }]] } }),
			'USD'
		);
		expect(same.lines).toEqual(['Items changed']);
	});

	it('names a status by its label, with its note', () => {
		const d = describeEntry(
			entry({
				action: 'status',
				changes: { status: ['quote', 'confirmed'], note: [null, 'Paid'] }
			}),
			'USD'
		);
		expect(d.title).toBe('Status');
		expect(d.lines).toEqual(['Quote → Confirmed', 'Paid']);
	});

	it('gives a new order its first status and nothing else', () => {
		const d = describeEntry(
			entry({ action: 'created', changes: { status: [null, 'quote'], notes: [null, 'x'] } }),
			'USD'
		);
		expect(d.title).toBe('Created');
		expect(d.lines).toEqual(['Status: Quote']);
	});

	it('says which order a duplicate came from', () => {
		const d = describeEntry(entry({ action: 'duplicated', changes: { from: [null, 12] } }), 'USD');
		expect(d.title).toBe('Duplicated');
		expect(d.lines).toEqual(['From order #12']);
	});

	it('says what a credit note took back', () => {
		const d = describeEntry(
			entry({
				entity: 'credit',
				action: 'created',
				changes: {
					number: [null, 'CN-1'],
					credited_on: [null, '2026-12-28'],
					money: [null, 17.9],
					tax: [null, 1.37],
					reason: [null, 'Broke in the post']
				}
			}),
			'USD'
		);
		expect(d).toEqual({
			title: 'Credit note CN-1',
			lines: ['$17.90 back, $1.37 of it tax', 'Broke in the post']
		});
	});

	it('says what a refund was, and what was voided', () => {
		const refund = describeEntry(
			entry({
				entity: 'payment',
				action: 'created',
				changes: {
					kind: [null, 'refund'],
					amount: [null, 10],
					method: [null, null],
					paid_on: [null, '2026-12-20']
				}
			}),
			'USD'
		);
		expect(refund.title).toBe('Refund');
		const voided = describeEntry(
			entry({
				entity: 'payment',
				action: 'voided',
				changes: { voided: [false, true], kind: ['refund', 'refund'], amount: [10, 10] }
			}),
			'USD'
		);
		expect(voided).toEqual({ title: 'Refund voided', lines: ['$10.00'] });
		const paymentVoided = describeEntry(
			entry({
				entity: 'payment',
				action: 'voided',
				changes: { voided: [false, true], kind: ['payment', 'payment'], amount: [5, 5] }
			}),
			'USD'
		);
		expect(paymentVoided.title).toBe('Payment voided');
	});

	it('says what a payment was', () => {
		const made = describeEntry(
			entry({
				entity: 'payment',
				action: 'created',
				changes: { amount: [null, 5], method: [null, 'Cash'], paid_on: [null, '2026-12-20'] }
			}),
			'USD'
		);
		expect(made).toEqual({ title: 'Payment', lines: ['$5.00 by Cash on Dec 20, 2026'] });
		const gone = describeEntry(
			entry({
				entity: 'payment',
				action: 'deleted',
				changes: { amount: [5, null], method: [null, null], paid_on: ['2026-12-20', null] }
			}),
			'USD'
		);
		expect(gone).toEqual({ title: 'Payment removed', lines: ['$5.00 on Dec 20, 2026'] });
	});

	it("says what the customer's details became", () => {
		const d = describeEntry(
			entry({
				action: 'details_refreshed',
				changes: { name: ['Dana', 'Dana Smith'], line1: ['12 Maple', '1 Oak Road'] }
			}),
			'USD'
		);
		expect(d).toEqual({
			title: "Customer's details updated",
			lines: ['Name: Dana → Dana Smith', 'Street: 12 Maple → 1 Oak Road']
		});
	});

	it('names the billing address, kept or changed', () => {
		expect(
			describeEntry(entry({ changes: { billing_address_id: [null, 'a2'] } }), 'USD').lines
		).toEqual(['Billing address changed']);
		expect(
			describeEntry(
				entry({
					action: 'details_refreshed',
					changes: { billing: ['9 Dock Rd', '1 New Rd'] }
				}),
				'USD'
			).lines
		).toEqual(['Billing address: 9 Dock Rd → 1 New Rd']);
	});

	it('says what was emailed, printed and deleted', () => {
		expect(
			describeEntry(entry({ action: 'emailed', changes: { to: [null, 'a@b.c'] } }), 'USD')
		).toEqual({ title: 'Emailed', lines: ['To a@b.c'] });
		expect(
			describeEntry(
				entry({ action: 'print_linked', changes: { item: [null, 'Vase'], pieces: [null, 2] } }),
				'USD'
			)
		).toEqual({ title: 'Print counted', lines: ['Vase: 2 pieces'] });
		expect(
			describeEntry(entry({ action: 'print_unlinked', changes: { item: [null, 'Vase'] } }), 'USD')
		).toEqual({ title: 'Print removed', lines: ['Vase'] });
		expect(
			describeEntry(
				entry({
					action: 'printed_by_hand',
					changes: { item: [null, 'Vase'], printed_by_hand: [0, 3] }
				}),
				'USD'
			)
		).toEqual({ title: 'Marked printed', lines: ['Vase: 0 → 3 pieces'] });
		expect(
			describeEntry(entry({ action: 'deleted', changes: { notes: ['x', null] } }), 'USD')
		).toEqual({ title: 'Deleted', lines: [] });
	});
});

describe('whoMade', () => {
	it('names the account, or what made it', () => {
		expect(whoMade(entry({}))).toBe('sam');
		expect(whoMade(entry({ actor_id: null, actor_name: null, via: 'Etsy' }))).toBe('Etsy');
		expect(whoMade(entry({ actor_id: null, actor_name: null }))).toBe('A removed account');
	});
});

describe('stock in the history', () => {
	it.each([
		['stock_kept', 'Leftovers kept as stock'],
		['stock_used', 'Taken from stock'],
		['stock_returned', 'Put back in stock']
	])('says %s in words', (action, title) => {
		const e = entry({ action, changes: { item: [null, 'Vase'], pieces: [null, 2] } });
		expect(describeEntry(e, 'USD')).toEqual({ title, lines: ['Vase: 2 pieces'] });
	});
});
