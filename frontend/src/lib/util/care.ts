// Words and numbers for looking after stock and gear: how long a filament
// lasts, how worn an item is, how long a spool has left in the dryer.

import type { DryingSession, Equipment, Reorder, TunedSettings, Wear } from '../api/types.ts';
import { grams } from './format.ts';

/** "less than a day", "about 1 day", "about 9 days". */
export function daysWords(days: number): string {
	if (days <= 0) return 'less than a day';
	return days === 1 ? 'about 1 day' : `about ${days} days`;
}

/** "about 9 days left at 32 g a day", or "used up" when nothing is left. */
export function forecastWords(f: {
	grams_left: number;
	grams_per_day: number;
	days_left: number;
}): string {
	if (f.grams_left <= 0) return `used up, at ${f.grams_per_day} g a day`;
	return `${daysWords(f.days_left)} left at ${f.grams_per_day} g a day`;
}

/** Whether a line of the reorder list is there only for running out, so "Not this one" fits. */
export function onlyByPace(r: Pick<Reorder, 'reasons'>): boolean {
	return r.reasons.length > 0 && r.reasons.every((x) => x === 'days');
}

/**
 * The points of a trend line in a 100 × 30 box, scaled to the values' own
 * range so small changes still show. Empty with fewer than two values.
 */
export function sparkPoints(values: readonly number[]): string {
	if (values.length < 2) return '';
	const lo = Math.min(...values);
	const span = Math.max(...values) - lo || 1;
	return values
		.map((v, i) => `${(i / (values.length - 1)) * 100},${28 - ((v - lo) / span) * 26}`)
		.join(' ');
}

/** 270 → "4 h 30 min", 240 → "4 h", 45 → "45 min". */
export function minutesWords(min: number): string {
	const m = Math.max(0, Math.round(min));
	const h = Math.floor(m / 60);
	if (h === 0) return `${m} min`;
	return m % 60 ? `${h} h ${m % 60} min` : `${h} h`;
}

/** "4 h at 55°C", "45 min", "at 55°C" or "" for a session with no plan. */
export function dryingPlan(s: Pick<DryingSession, 'planned_min' | 'temperature_c'>): string {
	const time = s.planned_min != null ? minutesWords(s.planned_min) : null;
	const temp = s.temperature_c != null ? `${s.temperature_c}°C` : null;
	if (time && temp) return `${time} at ${temp}`;
	return time ?? (temp ? `at ${temp}` : '');
}

/** How long a running session has left: "1 h 20 min left", "time is up", or "until you end it". */
export function dryingLeft(s: Pick<DryingSession, 'ends_at'>, now: Date): string {
	if (!s.ends_at) return 'until you end it';
	const min = Math.ceil((new Date(s.ends_at).getTime() - now.getTime()) / 60_000);
	return min <= 0 ? 'time is up' : `${minutesWords(min)} left`;
}

/** How long a finished session ran, in minutes; null while it runs. */
export function dryingRan(s: Pick<DryingSession, 'started_at' | 'ended_at'>): number | null {
	if (!s.ended_at) return null;
	return Math.max(
		0,
		Math.round((new Date(s.ended_at).getTime() - new Date(s.started_at).getTime()) / 60_000)
	);
}

/** A dryer among the equipment: its kind or name says so. */
export function isDryer(e: Pick<Equipment, 'kind' | 'name'>): boolean {
	return /\bdry(er|ing)?\b|dehydrat/i.test(`${e.kind ?? ''} ${e.name}`.replace(/[_-]+/g, ' '));
}

/** "212 h · 3,400 g · 600 g abrasive", leaving out what is zero; "No prints yet" for none. */
export function wearLine(w: Pick<Wear, 'prints' | 'hours' | 'grams' | 'abrasive_grams'>): string {
	if (!w.prints) return 'No prints yet';
	const parts = [`${w.hours} h`, grams(w.grams)];
	if (w.abrasive_grams > 0) parts.push(`${grams(w.abrasive_grams)} abrasive`);
	return parts.join(' · ');
}

/** How far towards a limit, 0 to 100; null without a limit. */
export function wearPct(value: number, limit: number | null): number | null {
	if (limit == null || limit <= 0) return null;
	return Math.min(100, Math.max(0, Math.round((value / limit) * 100)));
}

/** The nearest an item is to any of its limits, 0 to 100; null when it has none. */
export function wearNearest(w: Wear): number | null {
	const all = [
		wearPct(w.hours, w.replace_after_hours),
		wearPct(w.grams, w.replace_after_g),
		wearPct(w.abrasive_grams, w.replace_after_abrasive_g)
	].filter((p): p is number => p !== null);
	return all.length ? Math.max(...all) : null;
}

/** "0.6 mm nozzle", or "Any nozzle" for settings that aren't for one size. */
export function nozzleLabel(mm: number | null): string {
	return mm == null ? 'Any nozzle' : `${mm} mm nozzle`;
}

/** Whether a filament already has settings for this printer and nozzle size. */
export function hasTuned(
	rows: Pick<TunedSettings, 'printer_id' | 'nozzle_diameter_mm'>[],
	printerId: string | null,
	nozzle: number | null
): boolean {
	return rows.some(
		(r) => r.printer_id === printerId && (r.nozzle_diameter_mm ?? null) === (nozzle ?? null)
	);
}
