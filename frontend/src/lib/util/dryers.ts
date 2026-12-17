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
