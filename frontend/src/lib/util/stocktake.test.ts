import { describe, expect, it } from 'vitest';
import { checkOverdue, notCheckedSince } from './stocktake.ts';

const now = new Date('2026-12-24T12:00:00Z');
const spool = (last_checked_at: string | null, status = 'active') => ({
	last_checked_at,
	created_at: '2026-01-10T12:00:00Z',
	status: status as 'active'
});

describe('a spool not checked', () => {
	it('is overdue after the months set, counting from when it was added if never checked', () => {
		expect(checkOverdue(spool(null), 6, now)).toBe(true);
		expect(checkOverdue(spool(null), 12, now)).toBe(false);
		expect(checkOverdue(spool('2026-08-01T00:00:00Z'), 6, now)).toBe(false);
		expect(checkOverdue(spool('2026-08-01T00:00:00Z'), 3, now)).toBe(true);
	});
	it('is never overdue with the setting off, or once used up or archived', () => {
		expect(checkOverdue(spool(null), null, now)).toBe(false);
		expect(checkOverdue(spool(null, 'empty'), 3, now)).toBe(false);
		expect(checkOverdue(spool(null, 'archived'), 3, now)).toBe(false);
	});
	it('says since when', () => {
		expect(notCheckedSince(spool(null))).toBe('Not checked since Jan 10, 2026');
	});
});

describe('carrying on a stocktake', () => {
	it('counts the spools marked here and any checked since it started', async () => {
		const { seenSince } = await import('./stocktake.ts');
		const s = (id: string, last_checked_at: string | null) =>
			({ id, last_checked_at }) as Parameters<typeof seenSince>[0][number];
		const spools = [
			s('a', '2026-12-24T11:30:00Z'),
			s('b', '2026-12-24T10:00:00Z'),
			s('c', null),
			s('d', null)
		];
		expect(seenSince(spools, '2026-12-24T11:00:00Z', ['c'])).toEqual(['a', 'c']);
	});
});
