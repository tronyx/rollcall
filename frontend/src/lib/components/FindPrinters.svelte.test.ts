// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
	DiscoveryResult,
	FoundPrinter,
	Printer,
	PrinterConnection as PrinterConnectionType
} from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import FindPrinters from './FindPrinters.svelte';
import PrinterConnection from './PrinterConnection.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
});

const bambu: FoundPrinter = {
	kind: 'bambu',
	host: '192.168.1.50',
	name: 'Workshop X1C',
	serial: '01P00A123456789',
	model: 'X1 Carbon',
	set_up: false
};
const voron: FoundPrinter = {
	kind: 'moonraker',
	host: '192.168.1.60:7125',
	name: 'voron',
	serial: null,
	model: 'Voron 2.4',
	set_up: false
};

function found(printers: FoundPrinter[], notes: string[] = []): DiscoveryResult {
	return { printers, notes };
}

const find = () => fireEvent.click(screen.getByRole('button', { name: 'Find printers' }));

async function openScan(range: string) {
	await fireEvent.click(screen.getByRole('button', { name: 'Scan an address range' }));
	const field = screen.getByLabelText('Address range');
	await fireEvent.input(field, { target: { value: range } });
	await fireEvent.click(screen.getByRole('button', { name: 'Scan' }));
}

describe('FindPrinters', () => {
	it('lists the printers found', async () => {
		const asked = fakeServer(() => found([bambu, voron]));
		render(FindPrinters, { onpick: () => {} });
		await find();

		const rows = await screen.findAllByRole('listitem');
		expect(rows).toHaveLength(2);
		expect(asked.map((a) => `${a.method} ${a.path}`)).toEqual(['GET /printer-discovery']);
		for (const text of ['Bambu Lab', 'Workshop X1C', '192.168.1.50', 'X1 Carbon'])
			expect(rows[0].textContent).toContain(text);
		for (const text of ['Klipper (Moonraker)', 'voron', '192.168.1.60:7125', 'Voron 2.4'])
			expect(rows[1].textContent).toContain(text);
		expect(screen.getAllByRole('button', { name: 'Use this printer' })).toHaveLength(2);
	});

	it('marks printers already added', async () => {
		fakeServer(() => found([{ ...bambu, set_up: true }]));
		render(FindPrinters, { onpick: () => {} });
		await find();

		const row = await screen.findByRole('listitem');
		expect(row.textContent).toContain('Already added');
		expect(screen.queryByRole('button', { name: 'Use this printer' })).toBeNull();
	});

	it('shows the same serial number at two addresses as two printers', async () => {
		fakeServer(() => found([bambu, { ...bambu, host: '192.168.1.51' }]));
		render(FindPrinters, { onpick: () => {} });
		await find();
		expect(await screen.findAllByRole('listitem')).toHaveLength(2);
	});

	it('hands the printer you pick to the form', async () => {
		fakeServer(() => found([bambu, voron]));
		const onpick = vi.fn();
		render(FindPrinters, { onpick });
		await find();

		const use = await screen.findAllByRole('button', { name: 'Use this printer' });
		await fireEvent.click(use[1]);
		expect(onpick).toHaveBeenCalledExactlyOnceWith(voron);
	});

	it('explains why nothing was found', async () => {
		fakeServer(() => found([]));
		render(FindPrinters, { onpick: () => {} });
		await find();

		const why = await screen.findByText(/No printers answered/);
		expect(why.textContent).toMatch(/Docker/);
		expect(why.textContent).toMatch(/default network/);
		expect(why.textContent).toMatch(/can’t hear/);
		expect(why.textContent).toMatch(/host networking/);
		expect(screen.getByRole('button', { name: 'Scan an address range' })).toBeTruthy();
		expect(screen.queryByRole('listitem')).toBeNull();
	});

	it('shows the notes the server gives', async () => {
		const notes = [
			'UDP 2021 is in use, so Bambu Lab printers can’t be heard.',
			'The scan stopped after 20 seconds.'
		];
		fakeServer(() => found([voron], notes));
		render(FindPrinters, { onpick: () => {} });
		await find();

		for (const note of notes) expect(await screen.findByText(note)).toBeTruthy();
	});

	it('scans the range you give', async () => {
		const asked = fakeServer(({ path }) => (path.endsWith('/scan') ? found([voron]) : found([])));
		render(FindPrinters, { onpick: () => {} });
		await openScan(' 192.168.1.0/24 ');

		expect(await screen.findByText('voron')).toBeTruthy();
		expect(asked).toEqual([
			{ method: 'POST', path: '/printer-discovery/scan', body: { range: '192.168.1.0/24' } }
		]);
	});

	it("shows the server's error by the range field", async () => {
		const message = 'Scan local network addresses only: 10.x.x.x, 172.16-31.x.x and 192.168.x.x.';
		fakeServer(() => refusal(400, 'bad_request', message));
		render(FindPrinters, { onpick: () => {} });
		await openScan('8.8.8.0/24');

		const alert = await screen.findByRole('alert');
		expect(alert.textContent).toContain(message);
		const field = screen.getByLabelText('Address range');
		expect(field.getAttribute('aria-describedby')).toBe(alert.id);
		expect(field.getAttribute('aria-invalid')).toBe('true');
	});

	it('says so when another search is running', async () => {
		const message = 'Rollcall is already looking for printers. Try again in a few seconds.';
		fakeServer(() => refusal(409, 'conflict', message));
		render(FindPrinters, { onpick: () => {} });
		await find();

		expect((await screen.findByRole('alert')).textContent).toContain(message);
		// It can be tried again.
		const button = screen.getByRole('button', { name: 'Find printers' }) as HTMLButtonElement;
		expect(button.disabled).toBe(false);
	});

	it('says who can use it, in place of the buttons, to someone who may not', async () => {
		const message = 'Only an admin can look for printers on the local network.';
		fakeServer(() => refusal(403, 'forbidden', message));
		render(FindPrinters, { onpick: () => {} });
		const button = screen.getByRole('button', { name: 'Find printers' });
		button.focus();
		await find();

		const said = await screen.findByText(message);
		expect(screen.queryByRole('button', { name: 'Find printers' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Scan an address range' })).toBeNull();
		// Focus goes to the message, not nowhere, when the button is gone.
		await waitFor(() => expect(document.activeElement).toBe(said));
	});

	it('takes the buttons away for a refusal that says nothing', async () => {
		fakeServer(() => refusal(403, 'forbidden', ''));
		render(FindPrinters, { onpick: () => {} });
		await find();

		// What the client says for a refusal with no words of its own.
		const said = await screen.findByText('Request failed (403)');
		expect(screen.queryByRole('button', { name: 'Find printers' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Scan an address range' })).toBeNull();
		await waitFor(() => expect(document.activeElement).toBe(said));
	});

	it('says so too when a scan is refused to someone who may not', async () => {
		const message = 'Only an admin can look for printers on the local network.';
		fakeServer(() => refusal(403, 'forbidden', message));
		render(FindPrinters, { onpick: () => {} });
		await openScan('192.168.1.0/24');

		const said = await screen.findByText(message);
		expect(screen.queryByLabelText('Address range')).toBeNull();
		await waitFor(() => expect(document.activeElement).toBe(said));
	});

	it('asks for a range before it scans', async () => {
		const asked = fakeServer(() => found([]));
		render(FindPrinters, { onpick: () => {} });
		await openScan('   ');

		expect((await screen.findByRole('alert')).textContent).toContain('Enter the addresses to scan');
		expect(asked).toEqual([]);
	});

	it('shows by the range field that another search is running', async () => {
		const message = 'Rollcall is already looking for printers. Try again in a few seconds.';
		fakeServer(() => refusal(409, 'conflict', message));
		render(FindPrinters, { onpick: () => {} });
		await openScan('192.168.1.0/24');

		const alert = await screen.findByRole('alert');
		expect(alert.textContent).toContain(message);
		expect(screen.getByLabelText('Address range').getAttribute('aria-describedby')).toBe(alert.id);
	});

	it('shows two notes that say the same', async () => {
		fakeServer(() => found([voron], ['The same note.', 'The same note.']));
		render(FindPrinters, { onpick: () => {} });
		await find();
		expect(await screen.findAllByText('The same note.')).toHaveLength(2);
	});

	it('shows that it is looking while the search runs', async () => {
		let answer!: (r: DiscoveryResult) => void;
		fakeServer(() => new Promise<DiscoveryResult>((done) => (answer = done)));
		render(FindPrinters, { onpick: () => {} });
		await find();

		const looking = (await screen.findByRole('button', {
			name: 'Looking for printers…'
		})) as HTMLButtonElement;
		expect(looking.disabled).toBe(true);
		expect(screen.queryByRole('button', { name: 'Find printers' })).toBeNull();

		answer(found([bambu]));
		const again = (await screen.findByRole('button', {
			name: 'Find printers'
		})) as HTMLButtonElement;
		expect(again.disabled).toBe(false);
	});
});

describe('PrinterConnection with a found printer', () => {
	const printer = { id: 'p1', name: 'X1C', loaded: [] } as unknown as Printer;
	const prusa: FoundPrinter = {
		kind: 'prusalink',
		host: '192.168.1.70',
		name: 'mk4',
		serial: null,
		model: 'MK4',
		set_up: false
	};
	const octo: FoundPrinter = {
		kind: 'octoprint',
		host: '192.168.1.80:5000',
		name: 'octopi',
		serial: null,
		model: null,
		set_up: false
	};

	async function openForm(connection: PrinterConnectionType | null = null) {
		const view = render(PrinterConnection, {
			printer,
			connection,
			spools: [],
			onchange: () => {}
		});
		await fireEvent.click(
			screen.getByRole('button', { name: connection ? 'Edit' : '+ Connect this printer' })
		);
		await find();
		return view;
	}

	async function use(at: number) {
		const buttons = await screen.findAllByRole('button', { name: 'Use this printer' });
		await fireEvent.click(buttons[at]);
	}

	it('fills the form from a Bambu Lab printer and goes to its access code', async () => {
		const asked = fakeServer(() => found([voron, bambu]));
		await openForm();
		await use(1);

		expect((screen.getByLabelText('IP address *') as HTMLInputElement).value).toBe('192.168.1.50');
		expect((screen.getByLabelText('Serial number *') as HTMLInputElement).value).toBe(
			'01P00A123456789'
		);
		const code = screen.getByLabelText('Access code *') as HTMLInputElement;
		expect(code.value).toBe('');
		await waitFor(() => expect(document.activeElement).toBe(code));
		// Nothing is saved until you save the form.
		expect(asked.every((a) => a.method === 'GET')).toBe(true);
	});

	it('changes the kind of printer to the one found', async () => {
		fakeServer(() => found([voron, bambu]));
		await openForm();
		await use(0);

		const kind = screen.getByRole('radio', { name: /Klipper/ }) as HTMLInputElement;
		await waitFor(() => expect(kind.checked).toBe(true));
		expect((screen.getByLabelText('Address *') as HTMLInputElement).value).toBe(
			'192.168.1.60:7125'
		);
		await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText('API key')));
	});

	it('goes to the password of a Prusa printer', async () => {
		fakeServer(() => found([prusa]));
		await openForm();
		await use(0);

		await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText('Password *')));
		expect((screen.getByLabelText('IP address *') as HTMLInputElement).value).toBe('192.168.1.70');
	});

	it('goes to the API key of an OctoPrint printer', async () => {
		fakeServer(() => found([octo]));
		await openForm();
		await use(0);

		await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText('API key *')));
		expect((screen.getByLabelText('Address *') as HTMLInputElement).value).toBe(
			'192.168.1.80:5000'
		);
	});

	it("doesn't keep another printer's serial number for a Bambu Lab printer found without one", async () => {
		fakeServer(() => found([{ ...bambu, host: '192.168.1.51', serial: null }]));
		await openForm({
			kind: 'bambu',
			host: '192.168.1.50',
			serial: 'OLDSERIAL',
			username: null,
			enabled: true,
			has_secret: true,
			slots: [],
			live: { state: 'offline', trays: [] }
		} as unknown as PrinterConnectionType);
		expect((screen.getByLabelText('Serial number *') as HTMLInputElement).value).toBe('OLDSERIAL');
		await use(0);

		expect((screen.getByLabelText('IP address *') as HTMLInputElement).value).toBe('192.168.1.51');
		expect((screen.getByLabelText('Serial number *') as HTMLInputElement).value).toBe('');
	});

	it("doesn't save the form when you press Enter in the range field", async () => {
		const asked = fakeServer(({ path }) => (path.endsWith('/scan') ? found([voron]) : found([])));
		const { container } = await openForm();
		const submitted = vi.fn();
		container.querySelector('form')!.addEventListener('submit', submitted);
		await fireEvent.click(screen.getByRole('button', { name: 'Scan an address range' }));
		const field = screen.getByLabelText('Address range');
		await fireEvent.input(field, { target: { value: '192.168.1.0/24' } });
		const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
		field.dispatchEvent(enter);

		expect(enter.defaultPrevented).toBe(true);
		expect(await screen.findByText('voron')).toBeTruthy();
		expect(submitted).not.toHaveBeenCalled();
		expect(asked.map((a) => a.method)).toEqual(['GET', 'POST']);
		expect(asked.some((a) => a.method === 'PUT')).toBe(false);
	});
});
