// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Entry, Suggestion } from '../api.ts';
import { done, fakeServer, refusal, reply, writes } from '../testing/server.ts';
import Printers from './Printers.svelte';

const ENTRY = 'a6a1b0c2-1111-4c4c-9d9d-000000000001';
const MOVE = 'b6a1b0c2-2222-4c4c-9d9d-000000000002';
const NEW = 'c6a1b0c2-3333-4c4c-9d9d-000000000003';

const x1c: Entry = {
	id: ENTRY,
	kind: 'bambu',
	host: '192.168.1.20',
	ports: [8883, 990],
	name: 'X1C',
	serial: '00M00A000000001',
	model: 'X1 Carbon'
};
const moved: Suggestion = {
	id: MOVE,
	found: {
		kind: 'bambu',
		host: '192.168.1.44',
		name: 'X1C',
		serial: '00M00A000000001',
		model: 'X1 Carbon'
	},
	moves: ENTRY,
	seen: '2026-12-27T09:00:00Z'
};
const voron: Suggestion = {
	id: NEW,
	found: { kind: 'moonraker', host: '192.168.1.50', name: 'Voron', serial: null, model: null },
	moves: null,
	seen: '2026-12-27T09:00:00Z'
};

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

function show(onchange = vi.fn()) {
	render(Printers, { list: [x1c], suggestions: [moved, voron], onchange });
	return onchange;
}

describe('Printers', () => {
	it('lists the approved printers and what discovery suggests', () => {
		show();
		expect(screen.getByText('192.168.1.20')).toBeTruthy();
		expect(screen.getByText('X1C is now at 192.168.1.44.')).toBeTruthy();
		expect(screen.getByText('192.168.1.50')).toBeTruthy();
	});

	it('moves a listed printer to its new address with Move here', async () => {
		const asked = fakeServer(() => ({ ...x1c, host: '192.168.1.44' }));
		const onchange = show();
		await fireEvent.click(screen.getByRole('button', { name: 'Move X1C to 192.168.1.44' }));
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(writes(asked)).toEqual([`POST /api/list/${ENTRY}/move`]);
		expect(asked[0].body).toEqual({ suggestion: MOVE });
		expect(asked[0].headers['x-requested-with']).toBe('rollcall-helper');
	});

	it('adds a suggestion with Add', async () => {
		const asked = fakeServer(() => reply(201, x1c));
		const onchange = show();
		await fireEvent.click(screen.getByRole('button', { name: 'Add Voron' }));
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(writes(asked)).toEqual(['POST /api/list']);
		expect(asked[0].body).toEqual({ suggestion: NEW });
	});

	it('removes a printer from the list', async () => {
		const asked = fakeServer(() => done);
		const onchange = show();
		await fireEvent.click(screen.getByRole('button', { name: 'Remove X1C' }));
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(writes(asked)).toEqual([`DELETE /api/list/${ENTRY}`]);
	});

	it("adds one by its address, and shows the helper's refusal", async () => {
		const asked = fakeServer(() =>
			refusal(400, 'not_private', 'Only addresses on your local network can be added.')
		);
		show();
		await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'moonraker' } });
		await fireEvent.input(screen.getByLabelText('Address'), {
			target: { value: '8.8.8.8' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Add printer' }));
		expect(
			await screen.findByText('Only addresses on your local network can be added.')
		).toBeTruthy();
		expect(asked[0].body).toEqual({ kind: 'moonraker', host: '8.8.8.8', port: 7125 });
	});

	it('sends no port for a Bambu Lab printer typed in', async () => {
		const asked = fakeServer(() => reply(201, x1c));
		show();
		await fireEvent.input(screen.getByLabelText('Address'), {
			target: { value: '192.168.1.21' }
		});
		expect(screen.queryByLabelText('Port')).toBeNull();
		await fireEvent.click(screen.getByRole('button', { name: 'Add printer' }));
		expect(await screen.findByText('Added X1C.')).toBeTruthy();
		expect(asked[0].body).toEqual({ kind: 'bambu', host: '192.168.1.21' });
	});

	it("shows the helper's text for a printer already listed", async () => {
		fakeServer(() => refusal(409, 'listed', 'That printer is already on the list.'));
		show();
		await fireEvent.input(screen.getByLabelText('Address'), {
			target: { value: '192.168.1.20' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Add printer' }));
		expect(await screen.findByText('That printer is already on the list.')).toBeTruthy();
	});

	it('says so when nothing answered a scan', async () => {
		fakeServer(() => ({ found: 0 }));
		show();
		await fireEvent.input(screen.getByLabelText('Range'), {
			target: { value: '192.168.1.0/24' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Scan' }));
		expect(await screen.findByText('No printers answered.')).toBeTruthy();
	});

	it('scans a range and says how many printers answered', async () => {
		const asked = fakeServer(() => ({ found: 2 }));
		const onchange = show();
		await fireEvent.input(screen.getByLabelText('Range'), {
			target: { value: '192.168.1.0/24' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Scan' }));
		expect(await screen.findByText('Found 2 printers.')).toBeTruthy();
		expect(asked[0].body).toEqual({ range: '192.168.1.0/24' });
		expect(onchange).toHaveBeenCalled();
	});
});
