// Words for a printer's maintenance: how often a task comes round, how far
// along it is, and what each log entry was.

import type { MaintenanceEntry, MaintenanceTask } from '../api/types.ts';

const days = (n: number) => (n === 1 ? '1 day' : `${n} days`);

/** "every 200 h or 90 days", "every 200 h", "every 90 days". */
export function everyWords(t: Pick<MaintenanceTask, 'every_hours' | 'every_days'>): string {
	const parts = [
		t.every_hours != null ? `${t.every_hours} h` : null,
		t.every_days != null ? days(t.every_days) : null
	].filter((p) => p !== null);
	return `every ${parts.join(' or ')}`;
}

/** "143 h / 40 days since", with only what the task counts. */
export function sinceWords(
	t: Pick<MaintenanceTask, 'every_hours' | 'every_days' | 'hours_since' | 'days_since'>
): string {
	const parts = [
		t.every_hours != null ? `${Math.round(t.hours_since)} h` : null,
		t.every_days != null ? days(t.days_since) : null
	].filter((p) => p !== null);
	return `${parts.join(' / ')} since`;
}

/** How many tasks are due on each printer, by printer id. */
export function dueByPrinter(tasks: readonly MaintenanceTask[]): Record<string, number> {
	const n: Record<string, number> = {};
	for (const t of tasks) if (t.due) n[t.printer_id] = (n[t.printer_id] ?? 0) + 1;
	return n;
}

/** What a log entry was: its task, the part replaced, or its note. */
export function entryWords(e: MaintenanceEntry): { title: string; note: string | null } {
	if (e.task_name) return { title: e.task_name, note: e.note ?? null };
	if (e.equipment_name) return { title: `Replaced ${e.equipment_name}`, note: e.note ?? null };
	return { title: e.note ?? 'Maintenance', note: null };
}
