// Words and numbers for dryers: which slots are free, what goes where, and
// how long a spool has left in one.

import type { Dryer, DryingSession } from '../api/types.ts';
import { dryingRan, minutesWords } from './care.ts';

/** The slots with nothing drying in them, lowest first. */
export function freeSlots(d: Pick<Dryer, 'slots' | 'drying'>): number[] {
	const taken = new Set(d.drying.map((s) => s.slot));
	return Array.from({ length: d.slots }, (_, i) => i + 1).filter((n) => !taken.has(n));
}

/** A slot for each spool, the lowest free ones in order; null once none are left. */
export function prefillSlots(
	spoolIds: string[],
	d: Pick<Dryer, 'slots' | 'drying'>
): Record<string, number | null> {
	const free = freeSlots(d);
	return Object.fromEntries(spoolIds.map((id, i) => [id, free[i] ?? null]));
}

/** "1 h 20 min left", "less than a minute left", "until you end it" or "done". */
export function timeLeft(endsAt: string | null, now: Date): string {
	if (!endsAt) return 'until you end it';
	const ms = new Date(endsAt).getTime() - now.getTime();
	if (ms <= 0) return 'done';
	if (ms < 60_000) return 'less than a minute left';
	return `${minutesWords(Math.floor(ms / 60_000))} left`;
}

/** "2 of 4 slots drying", or "Empty". */
export function inUseLine(d: Pick<Dryer, 'slots' | 'drying'>): string {
	const n = d.drying.length;
	if (n === 0) return 'Empty';
	return `${n} of ${d.slots} ${d.slots === 1 ? 'slot' : 'slots'} drying`;
}

/**
 * Why a finished run ended, when that is worth saying: "ended early, 2 h 10
 * min of 4 h" for one ended by hand before its time, or "stopped when its
 * status changed". Null otherwise.
 */
export function endedText(
	s: Pick<DryingSession, 'ended_by' | 'started_at' | 'ended_at' | 'planned_min'>
): string | null {
	if (s.ended_by === 'other') return 'stopped when its status changed';
	if (s.ended_by !== 'hand' || s.planned_min == null) return null;
	const ran = dryingRan(s);
	if (ran == null || ran >= s.planned_min) return null;
	return `ended early, ${minutesWords(ran)} of ${minutesWords(s.planned_min)}`;
}

// For the wall view, which shows each dryer's slots and how its runs are going.

/** "drying for 1 h 20 min", or "just started" in its first minute. */
export function dryingFor(startedAt: string, now: Date): string {
	const min = Math.floor((now.getTime() - new Date(startedAt).getTime()) / 60_000);
	return min < 1 ? 'just started' : `drying for ${minutesWords(min)}`;
}

/** "40 min left", "less than a minute left", "Until stopped" or "Done". */
export function wallLeft(endsAt: string | null, now: Date): string {
	if (!endsAt) return 'Until stopped';
	const left = timeLeft(endsAt, now);
	return left === 'done' ? 'Done' : left;
}

/** Whether a run's planned time is up, though it hasn't been ended yet. */
export function isDone(s: Pick<DryingSession, 'ends_at'>, now: Date): boolean {
	return s.ends_at != null && new Date(s.ends_at).getTime() <= now.getTime();
}

/** How far along a planned run is, 0 to 100; null for one that runs until stopped. */
export function dryingPct(
	s: Pick<DryingSession, 'started_at' | 'planned_min'>,
	now: Date
): number | null {
	if (s.planned_min == null || s.planned_min <= 0) return null;
	const ran = (now.getTime() - new Date(s.started_at).getTime()) / 60_000;
	return Math.max(0, Math.min(100, Math.round((ran / s.planned_min) * 100)));
}

/** Each slot, 1 up, with what's drying in it; then any run without a slot. */
export function slotRows(
	d: Pick<Dryer, 'slots' | 'drying'>
): { slot: number | null; session: DryingSession | null }[] {
	const rows: { slot: number | null; session: DryingSession | null }[] = Array.from(
		{ length: d.slots },
		(_, i) => ({ slot: i + 1, session: d.drying.find((s) => s.slot === i + 1) ?? null })
	);
	for (const s of d.drying) {
		if (s.slot == null || s.slot < 1 || s.slot > d.slots) rows.push({ slot: null, session: s });
	}
	return rows;
}

/**
 * The first run of each timing in the dryer: runs that started together
 * with the same plan and temperature show as one. One batch can hold
 * several, since each spool left to its filament's settings gets its own.
 */
export function dryingRuns(drying: DryingSession[]): DryingSession[] {
	const seen = new Set<string>();
	return drying.filter((s) => {
		const key = `${s.started_at}|${s.planned_min}|${s.temperature_c}`;
		if (seen.has(key)) return false;
		seen.add(key);
		return true;
	});
}
