// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import type { Activity } from '#lib/api/types.ts';
import ActivityConsole from './ActivityConsole.svelte';

vi.mock('$app/paths', () => ({
	resolve: (p: string, params?: { id: string }) => (params ? p.replace('[id]', params.id) : p)
}));

function entry(over: Partial<Activity> = {}): Activity {
	return {
		id: '00000000-0000-0000-0000-000000000001',
		action: 'printed',
		actor_username: null,
		by_me: false,
		created_at: '2026-12-12T17:04:11Z',
		detail: '−68.97 g from HATCHBOX PLA True Black',
		owner_username: null,
		print_id: '00000000-0000-0000-0000-0000000000aa',
		spool_id: null,
		subject: 'Gift Box Base',
		...over
	};
}

describe('ActivityConsole', () => {
	it('shows each entry as a console line: who, what, and the detail under it', () => {
		render(ActivityConsole, { entries: [entry()], fresh: new Set<string>(), status: 'connected' });
		expect(screen.getByText('A printer')).toBeTruthy();
		expect(screen.getByRole('link', { name: 'Gift Box Base' })).toBeTruthy();
		expect(screen.getByText('−68.97 g from HATCHBOX PLA True Black')).toBeTruthy();
	});

	it('is dark whatever the mode, like the console on the website', () => {
		const { container } = render(ActivityConsole, {
			entries: [],
			fresh: new Set<string>(),
			status: 'connected'
		});
		expect(container.querySelector('section')?.classList.contains('dark')).toBe(true);
	});

	it('says whether live updates are coming in', () => {
		const { rerender } = render(ActivityConsole, {
			entries: [],
			fresh: new Set<string>(),
			status: 'connected'
		});
		expect(screen.getByRole('status').textContent).toMatch(/live/i);
		rerender({ entries: [], fresh: new Set<string>(), status: 'reconnecting' });
		expect(screen.getByRole('status').textContent).toMatch(/reconnecting/i);
	});

	it('slides in only the entries that just arrived', () => {
		const old = entry({ id: 'a' });
		const added = entry({ id: 'b', created_at: '2026-12-12T17:09:00Z' });
		const { container } = render(ActivityConsole, {
			entries: [added, old],
			fresh: new Set(['b']),
			status: 'connected'
		});
		expect(container.querySelectorAll('li.feed-in')).toHaveLength(1);
	});

	it('waits for activity when there is none', () => {
		render(ActivityConsole, { entries: [], fresh: new Set<string>(), status: 'connected' });
		expect(screen.getByText(/waiting for activity/i)).toBeTruthy();
	});

	it('says when a filter hides everything, rather than that nothing happened', () => {
		render(ActivityConsole, {
			entries: [],
			fresh: new Set<string>(),
			status: 'connected',
			filtered: true
		});
		expect(screen.getByText(/nothing matches this filter/i)).toBeTruthy();
		expect(screen.queryByText(/waiting for activity/i)).toBeNull();
	});
});
