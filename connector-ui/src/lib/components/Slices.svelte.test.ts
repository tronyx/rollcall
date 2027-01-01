// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Slices as State } from '../api.ts';
import { done, fakeServer, refusal, reply, writes } from '../testing/server.ts';
import Slices from './Slices.svelte';

afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

const pc = { id: 'c1', name: 'Workshop PC', added: '2027-01-01T10:00:00Z' };
const state = (over: Partial<State> = {}): State => ({
	local: false,
	computers: [],
	waiting: 0,
	why: null,
	last: null,
	dropped: null,
	...over
});

describe('Slices', () => {
	it('adds a computer and gives its settings file, once', async () => {
		const asked = fakeServer(() => reply(201, { id: 'c1', code: 'rcs_ab', fingerprint: 'AB:CD' }));
		const onchange = vi.fn();
		render(Slices, { slices: state(), onchange });
		await fireEvent.input(screen.getByLabelText("Computer's name"), {
			target: { value: 'Workshop PC' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }));

		const files: Blob[] = [];
		URL.createObjectURL = vi.fn((blob: Blob) => {
			files.push(blob);
			return 'blob:x';
		}) as typeof URL.createObjectURL;
		URL.revokeObjectURL = vi.fn();
		const names: string[] = [];
		vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
			this: HTMLAnchorElement
		) {
			names.push(this.download);
		});
		await fireEvent.click(
			await screen.findByRole('button', { name: 'Download the settings file' })
		);
		expect(names).toEqual(['rollcall-print.json']);
		const text = await new Promise<string>((resolve) => {
			const reader = new FileReader();
			reader.onload = () => resolve(String(reader.result));
			reader.readAsText(files[0]);
		});
		expect(JSON.parse(text)).toEqual({
			connector: location.origin,
			fingerprint: 'AB:CD',
			code: 'rcs_ab'
		});
		expect(asked[0].body).toEqual({ name: 'Workshop PC' });
		expect(onchange).toHaveBeenCalled();
		expect(document.body.textContent).not.toContain('rcs_ab');

		await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
		expect(screen.queryByRole('button', { name: 'Download the settings file' })).toBeNull();
		expect(screen.getByLabelText("Computer's name")).toBeTruthy();
	});

	it('says why one could not be added', async () => {
		fakeServer(() => refusal(409, 'too_many_computers', 'Remove one first.'));
		render(Slices, { slices: state(), onchange: vi.fn() });
		await fireEvent.input(screen.getByLabelText("Computer's name"), { target: { value: 'PC' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }));
		expect(await screen.findByText('Remove one first.')).toBeTruthy();
	});

	it('asks before it removes a computer', async () => {
		const asked = fakeServer(() => done);
		render(Slices, { slices: state({ computers: [pc] }), onchange: vi.fn() });
		await fireEvent.click(screen.getByRole('button', { name: 'Remove Workshop PC' }));
		expect(writes(asked)).toEqual([]);
		await fireEvent.click(screen.getByRole('button', { name: 'Yes, remove' }));
		await waitFor(() => expect(writes(asked)).toEqual(['DELETE /api/computers/c1']));
	});

	it('shows the line to copy in an app on this computer, and no computers', async () => {
		const writeText = vi.fn().mockResolvedValueOnce(undefined).mockRejectedValueOnce(new Error());
		vi.stubGlobal('navigator', { clipboard: { writeText } });
		render(Slices, { slices: state({ local: true }), onchange: vi.fn() });
		expect(screen.queryByRole('button', { name: 'Add a computer' })).toBeNull();
		const line = String.raw`"C:\Path\To\python.exe" "C:\Path\To\rollcall-print.py" --connector`;
		expect(screen.getByText(line)).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Copy the line' }));
		expect(await screen.findByText('Copied.')).toBeTruthy();
		expect(writeText).toHaveBeenCalledWith(line);
		await fireEvent.click(screen.getByRole('button', { name: 'Copy the line' }));
		expect(await screen.findByText(/couldn't be copied/)).toBeTruthy();
	});

	it('says how many wait and why, the last one sent and one that was dropped', () => {
		render(Slices, {
			slices: state({
				waiting: 2,
				why: 'Rollcall needs an update to take slices.',
				last: { name: 'Dragon.gcode', at: '2027-01-01T10:00:00Z' },
				dropped: 'Fox.gcode was dropped: it waited 24 hours.'
			}),
			onchange: vi.fn()
		});
		expect(
			screen.getByText(/2 slices are waiting to go to\s+Rollcall\. Rollcall needs an update/)
		).toBeTruthy();
		expect(screen.getByText('Dragon.gcode')).toBeTruthy();
		expect(screen.getByText('Fox.gcode was dropped: it waited 24 hours.')).toBeTruthy();
	});
});
