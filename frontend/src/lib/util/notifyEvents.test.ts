import { describe, expect, it } from 'vitest';
import {
	EVENT_CHOICES,
	defaultEvents,
	eventChoices,
	eventSummary,
	toggleEvent
} from './notifyEvents.ts';

describe('notification events', () => {
	it('offers the server’s own events to admins only', () => {
		expect(eventChoices(true, true)).toHaveLength(EVENT_CHOICES.length);
		const mine = eventChoices(false, false).map((e) => e.key);
		expect(mine).not.toContain('backup_failed');
		expect(mine).not.toContain('update_available');
		expect(mine).toContain('print_failed');
	});

	it('starts a new channel with what needs someone', () => {
		expect(defaultEvents(false, false)).toEqual([
			'print_failed',
			'printer_offline',
			'printer_error',
			'humidity_high',
			'maintenance_due'
		]);
		expect(defaultEvents(true, false)).toContain('backup_failed');
		expect(defaultEvents(true, false)).not.toContain('print_finished');
		// Offered, and off until it's ticked.
		expect(eventChoices(false, false).map((e) => e.key)).toContain('equipment_low');
		expect(defaultEvents(true, false)).not.toContain('equipment_low');
	});

	it('offers the orders’ events only with the Shop on', () => {
		const keys = (shop: boolean) => eventChoices(false, shop).map((e) => e.key);
		expect(keys(false)).not.toContain('order_due');
		expect(keys(true)).toEqual(
			expect.arrayContaining([
				'etsy_order',
				'quote_accepted',
				'order_due',
				'payment_late',
				'order_paid',
				'order_status'
			])
		);
		// What needs someone starts ticked; what only reports doesn't.
		expect(defaultEvents(false, true).slice(-4)).toEqual([
			'etsy_order',
			'quote_accepted',
			'order_due',
			'payment_late'
		]);
	});

	it('adds and removes an event, keeping the listed order', () => {
		expect(toggleEvent(['spool_emptied'], 'print_finished', true)).toEqual([
			'print_finished',
			'spool_emptied'
		]);
		expect(toggleEvent(['print_finished', 'spool_emptied'], 'print_finished', false)).toEqual([
			'spool_emptied'
		]);
		expect(toggleEvent(['print_finished'], 'print_finished', true)).toEqual(['print_finished']);
	});

	it('sums a channel up in words', () => {
		const c = {
			on_low_stock: true,
			on_print_pending: false,
			on_drying_due: false,
			events: ['print_failed', 'backup_failed'] as const
		};
		expect(eventSummary({ ...c, events: [...c.events] }, true, false)).toBe(
			'low stock, failed prints, failed backups'
		);
		// Someone who isn't an admin is never told about the server.
		expect(eventSummary({ ...c, events: [...c.events] }, false, false)).toBe(
			'low stock, failed prints'
		);
		expect(
			eventSummary(
				{ on_low_stock: false, on_print_pending: false, on_drying_due: false, events: [] },
				true,
				true
			)
		).toBe('nothing');
	});
});
