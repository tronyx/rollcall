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
	seen: '2026-12-27T09:00:00Z',
	via: 'ssdp',
	sender: null,
	ports: [8883, 990]
};
const voron: Suggestion = {
	id: NEW,
	found: { kind: 'moonraker', host: '192.168.1.50', name: 'Voron', serial: null, model: null },
	moves: null,
	seen: '2026-12-27T09:00:00Z',
	via: 'scan',
	sender: null,
	ports: [7125]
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
		expect(screen.getByText('A device using the name X1C answered at 192.168.1.44.')).toBeTruthy();
		expect(screen.getByText('192.168.1.50')).toBeTruthy();
	});

	it('moves a listed printer to its new address with Move here', async () => {
		const asked = fakeServer(() => ({ ...x1c, host: '192.168.1.44' }));
		const onchange = show();
		await fireEvent.click(
			screen.getByRole('button', { name: 'Move X1C to the device at 192.168.1.44' })
		);
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(writes(asked)).toEqual([`POST /api/list/${ENTRY}/move`]);
		expect(asked[0].body).toEqual({ suggestion: MOVE });
		expect(asked[0].headers['x-requested-with']).toBe('rollcall-connector');
	});

	it("doesn't ask for the API key line on a Bambu Lab move", () => {
		show();
		expect(screen.queryByText(/send it the printer's API key/)).toBeNull();
	});

	it('warns that a move by name sends the API key', async () => {
		const voronEntry: Entry = {
			id: ENTRY,
			kind: 'moonraker',
			host: '192.168.1.50',
			ports: [7125],
			name: 'Voron'
		};
		const renamed: Suggestion = {
			...voron,
			id: MOVE,
			found: { ...voron.found, host: '192.168.1.66' },
			moves: ENTRY,
			via: 'mdns'
		};
		render(Printers, { list: [voronEntry], suggestions: [renamed], onchange: vi.fn() });
		expect(
			screen.getByText('A device using the name Voron answered at 192.168.1.66.')
		).toBeTruthy();
		expect(
			screen.getByText(
				"Move it only if this is that printer: Rollcall will send it the printer's API key."
			)
		).toBeTruthy();
		expect(
			screen.getByRole('button', { name: 'Move Voron to the device at 192.168.1.66' })
		).toBeTruthy();
	});

	it('says how each suggestion was found', () => {
		const relayed: Suggestion = {
			...moved,
			id: 'd6a1b0c2-4444-4c4c-9d9d-000000000004',
			found: { ...moved.found, host: '192.168.1.45', name: 'Relayed', serial: null },
			moves: null,
			sender: '192.168.1.1'
		};
		const answered: Suggestion = {
			...voron,
			id: 'e6a1b0c2-5555-4c4c-9d9d-000000000005',
			found: { ...voron.found, host: '192.168.1.51', name: 'Answered' },
			via: 'mdns'
		};
		render(Printers, { list: [], suggestions: [relayed, answered, voron], onchange: vi.fn() });
		const card = (name: string) =>
			(
				screen.getByRole('button', { name: `Add ${name}` }).closest('li')?.textContent ?? ''
			).replace(/\s+/g, ' ');
		expect(card('Relayed')).toContain(
			"Announced by 192.168.1.1, not by the address above. Check the address is your printer's before you add it."
		);
		expect(card('Answered')).toContain(
			"Any device on your network can send this announcement. Check the address is your printer's before you add it."
		);
		// A scan: the connector connected to the address itself.
		expect(card('Voron')).not.toContain('Check the address');
		expect(card('Voron')).not.toContain('Announced by');
	});

	it('warns about a port that is not the usual one for its kind', () => {
		const odd: Suggestion = {
			...voron,
			found: { ...voron.found, host: '192.168.1.50:8080' },
			via: 'mdns',
			ports: [8080]
		};
		const usual: Suggestion = {
			...voron,
			id: MOVE,
			found: { ...voron.found, host: '192.168.1.52', name: 'Usual' },
			via: 'mdns'
		};
		const scanned: Suggestion = {
			...voron,
			id: 'f6a1b0c2-6666-4c4c-9d9d-000000000006',
			found: { ...voron.found, host: '192.168.1.53:8080', name: 'Scanned' },
			ports: [8080]
		};
		render(Printers, { list: [], suggestions: [odd, usual, scanned], onchange: vi.fn() });
		expect(screen.getByText('It uses port 8080. Moonraker usually uses port 7125.')).toBeTruthy();
		expect(screen.getAllByText(/usually uses port/)).toHaveLength(1);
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

	it("adds one by its address, and shows the Rollcall Connector's refusal", async () => {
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

	it("shows the Rollcall Connector's text for a printer already listed", async () => {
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
