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
		expect(eventChoices(true)).toHaveLength(EVENT_CHOICES.length);
		const mine = eventChoices(false).map((e) => e.key);
		expect(mine).not.toContain('backup_failed');
		expect(mine).not.toContain('update_available');
		expect(mine).toContain('print_failed');
	});

	it('starts a new channel with what needs someone', () => {
		expect(defaultEvents(false)).toEqual([
			'print_failed',
			'printer_offline',
			'printer_error',
			'humidity_high',
			'maintenance_due'
		]);
		expect(defaultEvents(true)).toContain('backup_failed');
		expect(defaultEvents(true)).not.toContain('print_finished');
		// Offered, and off until it's ticked.
		expect(eventChoices(false).map((e) => e.key)).toContain('equipment_low');
		expect(defaultEvents(true)).not.toContain('equipment_low');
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
		expect(eventSummary({ ...c, events: [...c.events] }, true)).toBe(
			'low stock, failed prints, failed backups'
		);
		// Someone who isn't an admin is never told about the server.
		expect(eventSummary({ ...c, events: [...c.events] }, false)).toBe('low stock, failed prints');
		expect(
			eventSummary(
				{ on_low_stock: false, on_print_pending: false, on_drying_due: false, events: [] },
				true
			)
		).toBe('nothing');
	});
});
