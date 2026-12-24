import { describe, expect, it } from 'vitest';
import type { MaintenanceEntry, MaintenanceTask } from '../api/types.ts';
import { dueByPrinter, entryWords, everyWords, sinceWords } from './maintenance.ts';

const task = (over: Partial<MaintenanceTask> = {}): MaintenanceTask =>
	({
		id: 't1',
		printer_id: 'p1',
		printer_name: 'X1C',
		name: 'Lubricate the Z rods',
		every_hours: 200,
		every_days: 90,
		notes: null,
		created_at: '2026-12-01T00:00:00Z',
		last_done_at: null,
		hours_since: 143.4,
		days_since: 40,
		due: false,
		due_soon: false,
		due_reason: null,
		...over
	}) as MaintenanceTask;

describe('maintenance words', () => {
	it('says how often and how far along, with what the task counts', () => {
		expect(everyWords(task())).toBe('every 200 h or 90 days');
		expect(sinceWords(task())).toBe('143 h / 40 days since');
		const hours = task({ every_days: null });
		expect(everyWords(hours)).toBe('every 200 h');
		expect(sinceWords(hours)).toBe('143 h since');
		const daily = task({ every_hours: null, every_days: 1, days_since: 1 });
		expect(everyWords(daily)).toBe('every 1 day');
		expect(sinceWords(daily)).toBe('1 day since');
	});

	it('counts due tasks by printer', () => {
		expect(
			dueByPrinter([
				task({ id: 'a', due: true }),
				task({ id: 'b', due: true }),
				task({ id: 'c', due_soon: true }),
				task({ id: 'd', printer_id: 'p2', due: true })
			])
		).toEqual({ p1: 2, p2: 1 });
	});

	it('names a log entry by its task, its part or its note', () => {
		const entry = (over: Partial<MaintenanceEntry>): MaintenanceEntry =>
			({
				id: 'e1',
				printer_id: 'p1',
				task_id: null,
				task_name: null,
				equipment_id: null,
				equipment_name: null,
				done_at: '2026-12-01T00:00:00Z',
				note: null,
				created_at: '2026-12-01T00:00:00Z',
				...over
			}) as MaintenanceEntry;
		expect(entryWords(entry({ task_name: 'Clean the bed', note: 'Soap' }))).toEqual({
			title: 'Clean the bed',
			note: 'Soap'
		});
		expect(entryWords(entry({ equipment_name: 'Brass 0.4' }))).toEqual({
			title: 'Replaced Brass 0.4',
			note: null
		});
		expect(entryWords(entry({ note: 'Replaced the belt' }))).toEqual({
			title: 'Replaced the belt',
			note: null
		});
	});
});
