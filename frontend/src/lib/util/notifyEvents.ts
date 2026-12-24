// The events a notification channel can be told about, in the order the
// settings list them.

import type { NotificationChannel, NotificationEvent } from '#lib/api/types.ts';

export interface EventChoice {
	key: NotificationEvent;
	/** As a checkbox: "Print finished". */
	label: string;
	/** In a channel's summary: "prints finishing". */
	short: string;
	/** Ticked on a new channel: the ones that need you, not the ones that only report. */
	byDefault: boolean;
	/** About the server, so only admins are ever told. */
	admin?: boolean;
	hint?: string;
}

export const EVENT_CHOICES: EventChoice[] = [
	{ key: 'print_finished', label: 'Print finished', short: 'prints finishing', byDefault: false },
	{
		key: 'print_failed',
		label: 'Print failed or stopped',
		short: 'failed prints',
		byDefault: true
	},
	{
		key: 'printer_offline',
		label: 'Printer offline, and back',
		short: 'printers offline',
		byDefault: true,
		hint: 'After ten minutes out of reach, so a restart isn’t told.'
	},
	{ key: 'printer_error', label: 'Printer error', short: 'printer errors', byDefault: true },
	{
		key: 'humidity_high',
		label: 'Humidity over your limit',
		short: 'high humidity',
		byDefault: true,
		hint: 'The limit is under General.'
	},
	{ key: 'spool_emptied', label: 'Spool used up', short: 'spools used up', byDefault: false },
	{
		key: 'drying_finished',
		label: 'Drying finished',
		short: 'drying done',
		byDefault: false,
		hint: 'When a drying session’s time is up, or a spool set to Drying has been in for its filament’s drying time.'
	},
	{
		key: 'maintenance_due',
		label: 'Maintenance due: a printer task, or a part to replace',
		short: 'maintenance due',
		byDefault: true,
		hint: 'When a printer’s maintenance task comes due, or an item on a printer passes the “replace after” limit you gave it on the Printers page.'
	},
	{
		key: 'equipment_low',
		label: 'Nozzles, plates or other spares running low',
		short: 'equipment running low',
		byDefault: false,
		hint: 'When an item has fewer than its Keep at least. Told again only after it’s been restocked.'
	},
	{
		key: 'backup_failed',
		label: 'Automatic backup failed',
		short: 'failed backups',
		byDefault: true,
		admin: true
	},
	{ key: 'backup_ok', label: 'Backup made', short: 'backups', byDefault: false, admin: true },
	{
		key: 'update_available',
		label: 'Newer Rollcall is out',
		short: 'updates',
		byDefault: false,
		admin: true
	}
];

/** The choices an account is offered: the server's own only for admins. */
export function eventChoices(isAdmin: boolean): EventChoice[] {
	return EVENT_CHOICES.filter((e) => isAdmin || !e.admin);
}

/** What a new channel starts with ticked. */
export function defaultEvents(isAdmin: boolean): NotificationEvent[] {
	return eventChoices(isAdmin)
		.filter((e) => e.byDefault)
		.map((e) => e.key);
}

/** `events` with `key` added or taken out, in the listed order. */
export function toggleEvent(
	events: NotificationEvent[],
	key: NotificationEvent,
	on: boolean
): NotificationEvent[] {
	const set = new Set(events);
	if (on) set.add(key);
	else set.delete(key);
	return EVENT_CHOICES.map((e) => e.key).filter((k) => set.has(k));
}

/** A channel's events in a few words, for its line in the list. */
export function eventSummary(
	c: Pick<NotificationChannel, 'on_low_stock' | 'on_print_pending' | 'on_drying_due' | 'events'>,
	isAdmin: boolean
): string {
	const on = [
		c.on_low_stock && 'low stock',
		c.on_print_pending && 'prints that wait',
		c.on_drying_due && 'drying due',
		...eventChoices(isAdmin)
			.filter((e) => c.events.includes(e.key))
			.map((e) => e.short)
	].filter(Boolean);
	return on.length ? on.join(', ') : 'nothing';
}
