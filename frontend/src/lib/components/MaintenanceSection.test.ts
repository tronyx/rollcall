// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { MaintenanceEntry, MaintenanceTask, Printer } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import MaintenanceSection from './MaintenanceSection.svelte';

const printer = { id: 'p1', name: 'X1C' } as Printer;

function task(over: Partial<MaintenanceTask> = {}): MaintenanceTask {
	return {
		id: 't1',
		printer_id: 'p1',
		printer_name: 'X1C',
		name: 'Lubricate the Z rods',
		every_hours: 200,
		every_days: 90,
		notes: null,
		created_at: '2026-12-01T00:00:00Z',
		last_done_at: null,
		hours_since: 143,
		days_since: 40,
		due: false,
		due_soon: false,
		due_reason: null,
		...over
	} as MaintenanceTask;
}

function entry(over: Partial<MaintenanceEntry> = {}): MaintenanceEntry {
	return {
		id: 'e1',
		printer_id: 'p1',
		task_id: null,
		task_name: null,
		equipment_id: null,
		equipment_name: null,
		done_at: '2026-12-20T10:00:00Z',
		note: 'Replaced the belt',
		created_at: '2026-12-20T10:00:00Z',
		...over
	} as MaintenanceEntry;
}

afterEach(() => vi.unstubAllGlobals());

describe('the Maintenance section', () => {
	it('lists tasks with how often and how far along, and the log', async () => {
		fakeServer(() => [entry(), entry({ id: 'e2', equipment_name: 'Brass 0.4', note: null })]);
		render(MaintenanceSection, {
			printer,
			tasks: [
				task(),
				task({ id: 't2', name: 'Clean the bed', every_hours: null, every_days: 30, due: true }),
				task({ id: 't3', name: 'Check the belts', due_soon: true })
			],
			onchanged: () => {}
		});
		expect(screen.getAllByText('every 200 h or 90 days · 143 h / 40 days since')).toHaveLength(2);
		expect(screen.getByText('every 30 days · 40 days since')).toBeTruthy();
		expect(screen.getByText('Due')).toBeTruthy();
		expect(screen.getByText('Due soon')).toBeTruthy();
		expect(await screen.findByText('Replaced the belt')).toBeTruthy();
		expect(screen.getByText('Replaced Brass 0.4')).toBeTruthy();
	});

	it('marks a task done and reads the log again', async () => {
		let entries: MaintenanceEntry[] = [];
		const asked = fakeServer(({ method, path }) => {
			if (method === 'POST') {
				entries = [entry({ task_id: 't1', task_name: 'Lubricate the Z rods', note: null })];
				return task({ hours_since: 0, days_since: 0, last_done_at: '2026-12-24T00:00:00Z' });
			}
			return path.endsWith('/log') ? entries : [];
		});
		const onchanged = vi.fn();
		render(MaintenanceSection, { printer, tasks: [task()], onchanged });
		await screen.findByText(/Nothing logged yet/);

		const done = screen.getByRole('button', { name: 'Done: Lubricate the Z rods' });
		expect(done.hasAttribute('data-write')).toBe(true);
		await fireEvent.click(done);
		await waitFor(() => expect(onchanged).toHaveBeenCalledOnce());
		expect(onchanged.mock.calls[0][0][0].hours_since).toBe(0);
		expect(asked).toContainEqual({
			method: 'POST',
			path: '/maintenance/tasks/t1/done',
			body: {}
		});
		// In the task list, and now in the log too.
		await waitFor(() => expect(screen.getAllByText('Lubricate the Z rods')).toHaveLength(2));
	});

	it('adds a free-form entry', async () => {
		let entries: MaintenanceEntry[] = [];
		const asked = fakeServer(({ method }) => {
			if (method === 'POST') {
				entries = [entry({ note: 'Tightened the bed screws' })];
				return entries[0];
			}
			return entries;
		});
		render(MaintenanceSection, { printer, tasks: [], onchanged: () => {} });
		await screen.findByText(/Nothing logged yet/);

		await fireEvent.click(screen.getByRole('button', { name: '+ Add entry' }));
		await fireEvent.input(screen.getByLabelText(/What was done/), {
			target: { value: ' Tightened the bed screws ' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Add entry' }));
		expect(await screen.findByText('Tightened the bed screws')).toBeTruthy();
		expect(asked).toContainEqual({
			method: 'POST',
			path: '/printers/p1/maintenance/log',
			body: { note: 'Tightened the bed screws' }
		});
	});

	it('adds a task with hours, days or both', async () => {
		const asked = fakeServer(({ method }) =>
			method === 'POST' ? task({ id: 't9', name: 'Clean the nozzle', every_hours: null }) : []
		);
		const onchanged = vi.fn();
		render(MaintenanceSection, { printer, tasks: [], onchanged });
		expect(screen.getByText('No tasks yet.')).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: '+ Add task' }));
		await fireEvent.input(screen.getByLabelText(/Task/), { target: { value: 'Clean the nozzle' } });
		await fireEvent.input(screen.getByLabelText('Every (days)'), { target: { value: '14' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Add task' }));
		await waitFor(() => expect(onchanged).toHaveBeenCalledOnce());
		expect(asked).toContainEqual({
			method: 'POST',
			path: '/printers/p1/maintenance/tasks',
			body: { name: 'Clean the nozzle', every_hours: null, every_days: 14, notes: null }
		});
		expect(onchanged.mock.calls[0][0].map((t: MaintenanceTask) => t.id)).toEqual(['t9']);
	});

	it('marks every control that changes something for view-only accounts to hide', async () => {
		fakeServer(() => [entry()]);
		render(MaintenanceSection, { printer, tasks: [task()], onchanged: () => {} });
		await screen.findByText('Replaced the belt');
		for (const name of [
			'+ Add task',
			'Done: Lubricate the Z rods',
			'Edit Lubricate the Z rods',
			'Delete Lubricate the Z rods',
			'+ Add entry',
			/Delete the entry/
		]) {
			expect(screen.getByRole('button', { name }).hasAttribute('data-write'), String(name)).toBe(
				true
			);
		}
	});
});
