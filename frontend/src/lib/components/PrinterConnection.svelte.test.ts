// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
	FoundPrinter,
	Connector,
	Printer,
	PrinterConnection as PrinterConnectionType
} from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import { hosting } from '#lib/state/hosting.svelte.ts';
import { HOSTED_PRINTERS } from '#lib/util/hosted.ts';
import PrinterConnection from './PrinterConnection.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
});

const OLD_KEY = 'dedf46f30dd5a723d6f6082bb811c27d44a4ef2017d4f7dbf8a1799c3f7ff5d8';
const NEW_KEY = '0a1b2c3d4e5f60718293a4b5c6d7e8f9ffeeddccbbaa99887766554433221100';
const CHANGED =
	"The printer's certificate has changed. If the printer was reset or its mainboard replaced, trust the new certificate in its connection settings. If not, something on your network may be pretending to be the printer.";
const AGAIN = "The printer's certificate changed again. Look at the new one before trusting it.";

const printer = { id: 'p1', name: 'X1C', loaded: [] } as unknown as Printer;

function connection(over: Partial<PrinterConnectionType> = {}): PrinterConnectionType {
	return {
		printer_id: 'p1',
		kind: 'bambu',
		host: '192.168.1.50',
		serial: '01P00A123456789',
		username: null,
		enabled: true,
		has_secret: true,
		certificate: null,
		new_certificate: null,
		slots: [],
		live: { state: 'online', message: null, trays: [], ams: [], faults: [] },
		...over
	} as unknown as PrinterConnectionType;
}

/** A connection Rollcall refused: the printer showed another key than the trusted one. */
function refused(): PrinterConnectionType {
	return connection({
		certificate: OLD_KEY,
		new_certificate: NEW_KEY,
		live: { state: 'offline', message: CHANGED, trays: [], ams: [], faults: [] }
	} as unknown as Partial<PrinterConnectionType>);
}

function show(c: PrinterConnectionType) {
	const onchange = vi.fn();
	const view = render(PrinterConnection, { printer, connection: c, spools: [], onchange });
	return { onchange, view };
}

const HEADING = "The printer's certificate has changed";
const QUESTION = 'Only trust it if you reset this printer or replaced its mainboard.';
const UNREACHABLE = 'Could not reach the printer at 192.168.1.50.';
/** The whole warning: what it says, and its buttons. */
const block = () => screen.getByRole('group', { name: HEADING });
const trustButton = () => screen.getByRole('button', { name: 'Trust the new certificate' });
const noTrustButton = () =>
	expect(screen.queryByRole('button', { name: 'Trust the new certificate' })).toBeNull();
/** Opens the confirmation. */
const ask = () => fireEvent.click(trustButton());
/** Says yes to it. */
const yes = () => fireEvent.click(screen.getByRole('button', { name: 'Yes, trust it' }));
const asking = () => screen.queryByText(QUESTION) !== null;

describe('PrinterConnection with a changed certificate', () => {
	it('shows the trusted key and the new one, shortened', () => {
		fakeServer(() => null);
		show(refused());

		const said = within(block()).getByRole('alert');
		expect(within(said).getByRole('heading', { name: HEADING })).toBeTruthy();
		expect(within(said).getByText('dedf 46f3 0dd5 a723')).toBeTruthy();
		expect(within(said).getByText('0a1b 2c3d 4e5f 6071')).toBeTruthy();
		// The buttons are in the block, outside what is read out.
		expect(within(block()).getByRole('button', { name: 'Trust the new certificate' })).toBeTruthy();
		expect(within(said).queryByRole('button')).toBeNull();
		// The block says it: the offline message isn't shown a second time.
		expect(screen.queryByText(CHANGED)).toBeNull();
		// The quiet line is for a printer whose key is the trusted one.
		expect(screen.queryByText(/Certificate key:/)).toBeNull();
	});

	it('still shows another message from the printer beside the block', () => {
		fakeServer(() => null);
		show({
			...refused(),
			live: { state: 'offline', message: UNREACHABLE, trays: [], ams: [], faults: [] }
		} as unknown as PrinterConnectionType);

		expect(screen.getByText(UNREACHABLE)).toBeTruthy();
		expect(within(block()).getByText('0a1b 2c3d 4e5f 6071')).toBeTruthy();
	});

	it('trusts the whole new key once you confirm', async () => {
		const trusted = connection({ certificate: NEW_KEY });
		const asked = fakeServer(() => trusted);
		const { onchange, view } = show(refused());

		await ask();
		expect(asking()).toBe(true);
		// The first button made way for the question, and nothing is sent yet.
		noTrustButton();
		await waitFor(() =>
			expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Yes, trust it' }))
		);
		expect(asked).toHaveLength(0);

		await yes();
		await waitFor(() => expect(onchange).toHaveBeenCalledWith(trusted));
		expect(asked).toEqual([
			{
				method: 'POST',
				path: '/printers/p1/connection/trust-certificate',
				body: { certificate: NEW_KEY }
			}
		]);

		// The page gives the answer back: the block goes, and the new key is the trusted one.
		await view.rerender({ printer, connection: trusted, spools: [], onchange });
		expect(screen.queryByRole('alert')).toBeNull();
		expect(screen.getByText(/Certificate key:/).textContent).toContain('0a1b 2c3d 4e5f 6071…');
		// Its buttons went with it: focus is on the section's heading.
		await waitFor(() =>
			expect(document.activeElement).toBe(
				screen.getByRole('heading', { name: 'Log prints from X1C' })
			)
		);
	});

	it('asks nothing of the server when you cancel', async () => {
		const asked = fakeServer(() => connection());
		const { onchange } = show(refused());

		await ask();
		await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

		expect(asked).toHaveLength(0);
		expect(onchange).not.toHaveBeenCalled();
		expect(asking()).toBe(false);
		await waitFor(() => expect(document.activeElement).toBe(trustButton()));
	});

	it('closes the confirmation when the printer shows another key meanwhile', async () => {
		const asked = fakeServer(() => connection());
		const { onchange, view } = show(refused());
		await ask();
		await waitFor(() =>
			expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Yes, trust it' }))
		);

		// The page reads the connections again: the printer now shows a third key.
		const third = 'ffff0000aaaa1111' + NEW_KEY.slice(16);
		await view.rerender({
			printer,
			connection: { ...refused(), new_certificate: third },
			spools: [],
			onchange
		});

		// Nothing to say yes to: the new key is there to look at first.
		await waitFor(() => expect(asking()).toBe(false));
		expect(screen.queryByRole('button', { name: 'Yes, trust it' })).toBeNull();
		expect(within(block()).getByText('ffff 0000 aaaa 1111')).toBeTruthy();
		await waitFor(() => expect(document.activeElement).toBe(trustButton()));
		expect(asked).toHaveLength(0);

		// Asked again, it is the key now shown that is sent.
		await ask();
		await yes();
		await waitFor(() => expect(asked).toHaveLength(1));
		expect(asked[0].body).toEqual({ certificate: third });
	});

	it('stays closed when the first key comes back', async () => {
		const asked = fakeServer(() => connection());
		const { onchange, view } = show(refused());
		await ask();

		const third = 'ffff0000aaaa1111' + NEW_KEY.slice(16);
		const props = (c: PrinterConnectionType) => ({ printer, connection: c, spools: [], onchange });
		await view.rerender(props({ ...refused(), new_certificate: third }));
		await waitFor(() => expect(asking()).toBe(false));
		await view.rerender(props(refused()));

		expect(asking()).toBe(false);
		expect(trustButton()).toBeTruthy();
		expect(asked).toHaveLength(0);
	});

	it('closes the confirmation when another printer is picked', async () => {
		const asked = fakeServer(() => connection());
		const { onchange, view } = show(refused());
		await ask();

		// Another printer, refused for the very same key.
		const other = { id: 'p2', name: 'P1S', loaded: [] } as unknown as Printer;
		await view.rerender({
			printer: other,
			connection: { ...refused(), printer_id: 'p2' },
			spools: [],
			onchange
		});

		await waitFor(() => expect(asking()).toBe(false));
		expect(trustButton()).toBeTruthy();
		expect(asked).toHaveLength(0);
	});

	it("shows the server's words in place of the button when the certificate changed again", async () => {
		fakeServer(() => refusal(409, 'conflict', AGAIN));
		const { onchange } = show(refused());

		await ask();
		await yes();

		const said = await within(block()).findByText(AGAIN);
		expect(said.getAttribute('role')).toBe('alert');
		noTrustButton();
		expect(asking()).toBe(false);
		expect(onchange).not.toHaveBeenCalled();
		// The buttons went: focus is on what is said in their place.
		await waitFor(() => expect(document.activeElement).toBe(said));
	});

	it('offers the button again for the key the printer shows next', async () => {
		fakeServer(() => refusal(409, 'conflict', AGAIN));
		const { onchange, view } = show(refused());
		await ask();
		await yes();
		await within(block()).findByText(AGAIN);

		const third = 'ffff0000aaaa1111' + NEW_KEY.slice(16);
		await view.rerender({
			printer,
			connection: { ...refused(), new_certificate: third },
			spools: [],
			onchange
		});

		expect(within(block()).getByText('ffff 0000 aaaa 1111')).toBeTruthy();
		expect(screen.queryByText(AGAIN)).toBeNull();
		expect(trustButton()).toBeTruthy();
	});

	it("doesn't show one printer's refusal on another with the same key", async () => {
		fakeServer(() => refusal(409, 'conflict', AGAIN));
		const { onchange, view } = show(refused());
		await ask();
		await yes();
		await within(block()).findByText(AGAIN);

		const other = { id: 'p2', name: 'P1S', loaded: [] } as unknown as Printer;
		await view.rerender({
			printer: other,
			connection: { ...refused(), printer_id: 'p2' },
			spools: [],
			onchange
		});

		expect(screen.queryByText(AGAIN)).toBeNull();
		expect(trustButton()).toBeTruthy();
	});

	it('says what went wrong beside the button for another failure', async () => {
		const answers: unknown[] = [
			refusal(403, 'forbidden', 'That printer belongs to someone else.'),
			connection({ certificate: NEW_KEY })
		];
		const asked = fakeServer(() => answers.shift());
		const { onchange } = show(refused());

		await ask();
		await yes();

		const said = await within(block()).findByText('That printer belongs to someone else.');
		expect(said.getAttribute('role')).toBe('alert');
		expect(asking()).toBe(false);
		await waitFor(() => expect(document.activeElement).toBe(trustButton()));

		// Trying again takes the message away, and sends the same key.
		await ask();
		expect(screen.queryByText('That printer belongs to someone else.')).toBeNull();
		await yes();
		await waitFor(() => expect(onchange).toHaveBeenCalledTimes(1));
		expect(asked.map((a) => a.body)).toEqual([{ certificate: NEW_KEY }, { certificate: NEW_KEY }]);
	});
});

describe('PrinterConnection with a trusted certificate', () => {
	it('shows the key in a quiet line', () => {
		show(connection({ certificate: OLD_KEY }));

		expect(screen.getByText(/Certificate key:/).textContent).toContain('dedf 46f3 0dd5 a723…');
		expect(screen.queryByRole('alert')).toBeNull();
		expect(screen.queryByRole('button', { name: 'Trust the new certificate' })).toBeNull();
	});

	it('shows nothing before a Bambu Lab printer has connected', () => {
		show(connection());

		expect(screen.queryByText(/Certificate key:/)).toBeNull();
		expect(screen.queryByRole('alert')).toBeNull();
	});

	it('shows nothing for a Klipper printer', () => {
		show(connection({ kind: 'moonraker', serial: null }));

		expect(screen.queryByText(/Certificate key:/)).toBeNull();
		expect(screen.queryByText(/certificate/i)).toBeNull();
		expect(screen.queryByRole('alert')).toBeNull();
	});
});

/** A connector as the server lists it. */
function connector(id: string, name: string, over: Partial<Connector> = {}): Connector {
	return {
		id,
		name,
		paired: true,
		connected: true,
		platform: 'linux-x86_64',
		version: '0.1.0',
		protocol: 1,
		created_at: '2026-12-01T10:00:00Z',
		last_seen_at: '2026-12-26T10:00:00Z',
		...over
	} as Connector;
}
const workshop = connector('h1', 'Workshop');
const garage = connector('h2', 'Garage', { connected: false });
/** Added, and its pairing code not entered yet: nothing connects through it. */
const waiting = connector('h3', 'Shed', { paired: false, connected: false });

/** A Klipper printer on Workshop's list. */
const listed: FoundPrinter = {
	kind: 'moonraker',
	host: 'voron.lan',
	name: 'Voron',
	serial: null,
	model: null,
	set_up: false,
	connector: { id: 'h1', name: 'Workshop' }
};
/** A Bambu Lab printer on Workshop's list. */
const listedBambu: FoundPrinter = {
	kind: 'bambu',
	host: '10.0.0.7',
	name: 'X1C',
	serial: '01S00C987654321',
	model: 'X1 Carbon',
	set_up: false,
	connector: { id: 'h1', name: 'Workshop' }
};

describe('PrinterConnection choosing how the printer is reached', () => {
	beforeEach(() => {
		hosting.hosted = false;
	});

	/** A Rollcall with these connectors, where Find printers finds `found`. */
	function serving(
		connectors: Connector[] | null,
		found: FoundPrinter[] = [],
		saved = connection()
	) {
		return fakeServer(({ method, path }) => {
			if (path === '/connectors') return connectors ?? refusal(403, 'forbidden', 'Not for you.');
			if (path === '/printer-discovery') return { printers: found, notes: [] };
			return method === 'PUT' ? saved : null;
		});
	}

	/** Opens the form, once the connectors are here. */
	async function open(c: PrinterConnectionType | null, asked: { path: string }[]) {
		const onchange = vi.fn();
		render(PrinterConnection, { printer, connection: c, spools: [], onchange });
		// A printer's card asks for no connectors until its form is opened.
		expect(asked).toEqual([]);
		await fireEvent.click(
			screen.getByRole('button', { name: c ? 'Edit' : '+ Connect this printer' })
		);
		await waitFor(() => expect(asked.some((a) => a.path === '/connectors')).toBe(true));
		// The answer is in the form a moment after it was asked for.
		await new Promise((r) => setTimeout(r, 0));
		return onchange;
	}
	const ways = () => screen.getByRole('radiogroup', { name: 'Connect through' });
	const way = (name: string) => within(ways()).getByRole('radio', { name }) as HTMLInputElement;
	const chosen = () =>
		(within(ways()).getAllByRole('radio') as HTMLInputElement[])
			.filter((r) => r.checked)
			.map((r) => r.closest('label')!.textContent!.trim());
	const submit = (name: string) =>
		fireEvent.submit(screen.getByRole('button', { name }).closest('form')!);
	const put = (asked: { method: string; body: unknown }[]) =>
		asked.filter((a) => a.method === 'PUT').map((a) => a.body as Record<string, unknown>);
	async function pick(at = 0) {
		await fireEvent.click(screen.getByRole('button', { name: 'Find printers' }));
		const buttons = await screen.findAllByRole('button', { name: 'Use this printer' });
		await fireEvent.click(buttons[at]);
	}

	it('offers Directly and each paired Rollcall Connector, with Directly chosen for a new printer', async () => {
		const asked = serving([workshop, garage, waiting]);
		await open(null, asked);

		await waitFor(() =>
			expect(
				within(ways())
					.getAllByRole('radio')
					.map((r) => r.closest('label')!.textContent!.trim())
			).toEqual(['Directly', 'Workshop', 'Garage (not connected)'])
		);
		expect(chosen()).toEqual(['Directly']);
		expect(screen.getByRole('button', { name: 'Help: Connect through' })).toBeTruthy();
	});

	it('has nothing to choose without a Rollcall Connector, and saves a direct connection', async () => {
		const asked = serving([]);
		const onchange = await open(null, asked);

		expect(screen.queryByRole('radiogroup', { name: 'Connect through' })).toBeNull();
		await submit('Connect');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)).toHaveLength(1);
		expect(put(asked)[0]).toMatchObject({ connector_id: null, direct: true });
	});

	it("fills the kind, address, serial number and Rollcall Connector from a Rollcall Connector's printer", async () => {
		const asked = serving([workshop, garage], [listed, listedBambu]);
		const onchange = await open(null, asked);
		await pick(1);

		await waitFor(() => expect(chosen()).toEqual(['Workshop']));
		expect((screen.getByRole('radio', { name: /Bambu Lab/ }) as HTMLInputElement).checked).toBe(
			true
		);
		const address = screen.getByLabelText('IP address *') as HTMLInputElement;
		expect(address.value).toBe('10.0.0.7');
		// The address is the connector's list's, not one to type.
		expect(address.readOnly).toBe(true);
		// Nor is the kind, and the group says why.
		const kinds = screen.getByRole('radiogroup', { name: 'Kind of printer' });
		const why = document.getElementById(kinds.getAttribute('aria-describedby')!);
		expect(why?.textContent).toContain('come from the Rollcall Connector’s list');
		expect((screen.getByLabelText('Serial number *') as HTMLInputElement).value).toBe(
			'01S00C987654321'
		);
		const code = screen.getByLabelText('Access code *') as HTMLInputElement;
		await waitFor(() => expect(document.activeElement).toBe(code));

		await fireEvent.input(code, { target: { value: '12345678' } });
		await submit('Connect');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)).toEqual([
			{
				kind: 'bambu',
				host: '10.0.0.7',
				serial: '01S00C987654321',
				username: null,
				secret: '12345678',
				enabled: true,
				connector_id: 'h1',
				direct: false
			}
		]);
	});

	it("never puts a Rollcall Connector's address into a direct connection: Directly empties it", async () => {
		const asked = serving([workshop], [listed]);
		const onchange = await open(null, asked);
		await pick();
		await waitFor(() => expect(chosen()).toEqual(['Workshop']));
		expect((screen.getByLabelText('Address *') as HTMLInputElement).value).toBe('voron.lan');

		await fireEvent.click(way('Directly'));
		const address = screen.getByLabelText('Address *') as HTMLInputElement;
		await waitFor(() => expect(address.value).toBe(''));
		expect(address.readOnly).toBe(false);
		expect(chosen()).toEqual(['Directly']);

		// What is typed then is an address like any other: the server checks it.
		await fireEvent.input(address, { target: { value: '192.168.1.60' } });
		await submit('Connect');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)[0]).toMatchObject({ host: '192.168.1.60', connector_id: null, direct: true });
	});

	it("puts a Rollcall Connector's address back when a Rollcall Connector is chosen again", async () => {
		// As when the arrow keys pass through Directly on the way to another connector.
		const asked = serving([workshop, garage], [listed]);
		await open(null, asked);
		await pick();
		await waitFor(() => expect(chosen()).toEqual(['Workshop']));
		const address = screen.getByLabelText('Address *') as HTMLInputElement;

		await fireEvent.click(way('Directly'));
		await waitFor(() => expect(address.value).toBe(''));
		await fireEvent.click(way('Garage (not connected)'));
		await waitFor(() => expect(address.value).toBe('voron.lan'));
		expect(address.readOnly).toBe(true);
	});

	it('takes a typed address out of the field for a Rollcall Connector, and puts it back for Directly', async () => {
		const asked = serving([workshop]);
		await open(null, asked);
		const address = screen.getByLabelText('IP address *') as HTMLInputElement;
		await fireEvent.input(address, { target: { value: '192.168.1.50' } });
		await waitFor(() => expect(way('Workshop')).toBeTruthy());

		// It isn't one from the connector's list, and couldn't be changed there.
		await fireEvent.click(way('Workshop'));
		await waitFor(() => expect(address.value).toBe(''));
		expect(address.readOnly).toBe(true);
		await fireEvent.click(way('Directly'));
		await waitFor(() => expect(address.value).toBe('192.168.1.50'));
		expect(address.readOnly).toBe(false);
	});

	it('keeps the kind with each address, and no code typed for the other printer', async () => {
		const asked = serving([workshop], [listed]);
		await open(null, asked);
		await pick();
		await waitFor(() => expect(chosen()).toEqual(['Workshop']));
		const kind = (name: RegExp) => screen.getByRole('radio', { name }) as HTMLInputElement;

		// Directly: another printer, of another kind, with its own code.
		await fireEvent.click(way('Directly'));
		await fireEvent.click(kind(/Bambu Lab/));
		await fireEvent.input(await screen.findByLabelText('IP address *'), {
			target: { value: '192.168.1.50' }
		});
		await fireEvent.input(screen.getByLabelText('Access code *'), {
			target: { value: '12345678' }
		});

		// Back to the connector: its printer as it was picked, and not that code.
		await fireEvent.click(way('Workshop'));
		await waitFor(() => expect(kind(/Klipper/).checked).toBe(true));
		expect((screen.getByLabelText('Address *') as HTMLInputElement).value).toBe('voron.lan');
		expect((screen.getByLabelText('API key') as HTMLInputElement).value).toBe('');

		// And the direct one comes back with its kind too.
		await fireEvent.click(way('Directly'));
		await waitFor(() => expect(kind(/Bambu Lab/).checked).toBe(true));
		expect((screen.getByLabelText('IP address *') as HTMLInputElement).value).toBe('192.168.1.50');
		expect((screen.getByLabelText('Serial number *') as HTMLInputElement).value).toBe('');
	});

	it("doesn't carry a code typed for a Rollcall Connector's printer over to Directly", async () => {
		const asked = serving([workshop], [listedBambu]);
		const onchange = await open(null, asked);
		await pick();
		await waitFor(() => expect(chosen()).toEqual(['Workshop']));
		const code = screen.getByLabelText('Access code *') as HTMLInputElement;
		await fireEvent.input(code, { target: { value: '12345678' } });

		// Directly for the first time: nothing to put back, and the address goes.
		await fireEvent.click(way('Directly'));
		await waitFor(() => expect(code.value).toBe(''));
		// A code typed there stays while the address does.
		await fireEvent.input(screen.getByLabelText('IP address *'), {
			target: { value: '192.168.1.50' }
		});
		await fireEvent.input(code, { target: { value: '87654321' } });
		await submit('Connect');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)[0]).toMatchObject({ host: '192.168.1.50', secret: '87654321' });
	});

	describe('with a saved secret', () => {
		const KEPT = 'Saved; leave empty to keep it';
		const code = () => screen.getByLabelText(/^Access code/) as HTMLInputElement;
		/** The field asks for the code anew: marked, required, and without the saved one's hint. */
		const asksAnew = () =>
			code().required && code().placeholder !== KEPT && !!screen.queryByLabelText('Access code *');
		const keeps = () =>
			!code().required && code().placeholder === KEPT && !screen.queryByLabelText('Access code *');
		const WHY =
			'Moving between a Rollcall Connector and Directly forgets the saved one, because the same address can be another device on the other network. Enter it again.';
		/** The field says why the saved code is asked for again. */
		const saysWhy = () => {
			const why = screen.queryByText(WHY);
			return !!why && code().getAttribute('aria-describedby') === why.id;
		};
		const saysNothing = () => !screen.queryByText(WHY) && !code().hasAttribute('aria-describedby');
		/** The same printer as the saved connection's, on Workshop's list. */
		const sameAddress: FoundPrinter = {
			...listedBambu,
			host: '192.168.1.50',
			serial: '01P00A123456789'
		};

		it('asks for it again when a direct connection goes through a Rollcall Connector', async () => {
			const asked = serving([workshop], [sameAddress]);
			await open(connection(), asked);
			expect(keeps()).toBe(true);

			await pick();
			await waitFor(() => expect(chosen()).toEqual(['Workshop']));
			expect((screen.getByLabelText('IP address *') as HTMLInputElement).value).toBe(
				'192.168.1.50'
			);
			expect(asksAnew()).toBe(true);
			expect(saysWhy()).toBe(true);
		});

		it('says why only while the way crosses between Directly and a Rollcall Connector', async () => {
			const asked = serving([workshop, garage]);
			await open(connection({ connector: { id: 'h1', name: 'Workshop' } }), asked);
			expect(saysNothing()).toBe(true);

			// From one connector to another nothing is forgotten.
			await fireEvent.click(way('Garage (not connected)'));
			await waitFor(() => expect(chosen()).toEqual(['Garage (not connected)']));
			expect(saysNothing()).toBe(true);

			await fireEvent.click(way('Directly'));
			await waitFor(() => expect(saysWhy()).toBe(true));

			await fireEvent.click(way('Workshop'));
			await waitFor(() => expect(saysNothing()).toBe(true));
		});

		it('stops saying why once a secret is typed', async () => {
			const asked = serving([workshop]);
			await open(connection({ connector: { id: 'h1', name: 'Workshop' } }), asked);
			await fireEvent.click(way('Directly'));
			await waitFor(() => expect(saysWhy()).toBe(true));

			await fireEvent.input(code(), { target: { value: '12345678' } });
			await waitFor(() => expect(saysNothing()).toBe(true));
			// Emptied again, it is asked for again, with the reason.
			await fireEvent.input(code(), { target: { value: ' ' } });
			await waitFor(() => expect(saysWhy()).toBe(true));
		});

		it('says to enter it again only if the printer needs one, where the key is optional', async () => {
			const asked = serving([workshop]);
			const klipper = connection({
				kind: 'moonraker',
				host: 'voron.lan',
				serial: null,
				connector: { id: 'h1', name: 'Workshop' }
			});
			await open(klipper, asked);
			await fireEvent.click(way('Directly'));

			const key = screen.getByLabelText('API key') as HTMLInputElement;
			const why = await screen.findByText(
				'Moving between a Rollcall Connector and Directly forgets the saved one, because the same address can be another device on the other network. Enter it again if the printer needs one.'
			);
			expect(key.getAttribute('aria-describedby')).toBe(why.id);
			expect(screen.queryByText(WHY)).toBeNull();
		});

		it('says nothing of a secret when none was saved', async () => {
			const asked = serving([workshop]);
			await open(connection({ has_secret: false }), asked);
			await fireEvent.click(way('Workshop'));
			await waitFor(() => expect(chosen()).toEqual(['Workshop']));
			expect(saysNothing()).toBe(true);
		});

		it('asks for it again when a Rollcall Connector connection goes direct, not for another Rollcall Connector', async () => {
			const asked = serving([workshop, garage]);
			await open(connection({ connector: { id: 'h1', name: 'Workshop' } }), asked);
			expect(chosen()).toEqual(['Workshop']);
			expect(keeps()).toBe(true);

			// Another connector is the same side: the address stays, and the code.
			await fireEvent.click(way('Garage (not connected)'));
			await waitFor(() => expect(chosen()).toEqual(['Garage (not connected)']));
			expect(keeps()).toBe(true);

			// Directly, the same address typed again is still another side.
			await fireEvent.click(way('Directly'));
			await fireEvent.input(screen.getByLabelText('IP address *'), {
				target: { value: '192.168.1.50' }
			});
			await waitFor(() => expect(asksAnew()).toBe(true));

			// And back through the connector it was saved for, it is kept.
			await fireEvent.click(way('Workshop'));
			await waitFor(() => expect(keeps()).toBe(true));
		});

		it("counts a connection whose Rollcall Connector was removed as a Rollcall Connector's", async () => {
			const asked = serving([workshop]);
			const lost = connection({
				enabled: false,
				connector: null,
				connector_removed: true
			} as unknown as Partial<PrinterConnectionType>);
			await open(lost, asked);
			expect(chosen()).toEqual([]);
			expect(keeps()).toBe(true);

			await fireEvent.click(way('Workshop'));
			await waitFor(() => expect(chosen()).toEqual(['Workshop']));
			expect(keeps()).toBe(true);

			await fireEvent.click(way('Directly'));
			await fireEvent.input(screen.getByLabelText('IP address *'), {
				target: { value: '192.168.1.50' }
			});
			await waitFor(() => expect(asksAnew()).toBe(true));
		});
	});

	it("asks for the printer from the Rollcall Connector's list before it saves through a Rollcall Connector", async () => {
		const asked = serving([workshop]);
		await open(null, asked);
		await waitFor(() => expect(way('Workshop')).toBeTruthy());
		await fireEvent.click(way('Workshop'));
		await submit('Connect');

		expect((await screen.findByRole('alert')).textContent).toContain(
			"Choose the printer from the Rollcall Connector's list: press Find printers."
		);
		expect(put(asked)).toEqual([]);
	});

	it('keeps the Rollcall Connector of a connection, and sends it back', async () => {
		const through = connection({
			kind: 'moonraker',
			host: 'voron.lan',
			serial: null,
			connector: { id: 'h2', name: 'Garage' }
		} as unknown as Partial<PrinterConnectionType>);
		const asked = serving([workshop, garage], [], through);
		const onchange = await open(through, asked);

		await waitFor(() => expect(chosen()).toEqual(['Garage (not connected)']));
		await submit('Save');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)[0]).toMatchObject({ host: 'voron.lan', connector_id: 'h2', direct: false });
	});

	it('lets an account that is no longer shown the Rollcall Connectors turn its printer off', async () => {
		const through = connection({
			kind: 'moonraker',
			host: 'voron.lan',
			serial: null,
			connector: { id: 'h1', name: 'Workshop' }
		} as unknown as Partial<PrinterConnectionType>);
		const asked = serving(null, [], through);
		const onchange = await open(through, asked);

		// The connector it has is still there to keep.
		expect(chosen()).toEqual(['Workshop']);
		await fireEvent.click(screen.getByRole('checkbox', { name: /Connected/ }));
		await submit('Save');
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(put(asked)).toEqual([
			{
				kind: 'moonraker',
				host: 'voron.lan',
				serial: null,
				username: null,
				secret: null,
				enabled: false,
				connector_id: 'h1',
				direct: false
			}
		]);
	});

	describe('for a printer whose Rollcall Connector was removed', () => {
		const QUESTION = 'How should Rollcall reach this printer?';
		/** It was on when its connector was removed, unless `wasOn` says otherwise. */
		const lost = (wasOn = true) =>
			connection({
				kind: 'moonraker',
				host: 'voron.lan',
				serial: null,
				enabled: false,
				has_secret: false,
				connector: null,
				connector_removed: true,
				enabled_before_removal: wasOn
			});

		it('says on the card that it has to be chosen', () => {
			serving([]);
			show(lost());

			expect(screen.getByText('Turned off')).toBeTruthy();
			expect(
				screen.getByText(
					'The Rollcall Connector this printer connected through was removed. Edit the connection to choose how Rollcall reaches the printer.'
				)
			).toBeTruthy();
		});

		it('asks how to reach it, with nothing chosen, also when no Rollcall Connector is left', async () => {
			const asked = serving([]);
			await open(lost(), asked);

			expect(screen.getByText(QUESTION)).toBeTruthy();
			expect(chosen()).toEqual([]);
			expect(way('Directly').checked).toBe(false);
		});

		it("doesn't ask it of a connection that never had a Rollcall Connector", async () => {
			const asked = serving([workshop]);
			await open(connection({ connector: null, connector_removed: false }), asked);

			await waitFor(() => expect(chosen()).toEqual(['Directly']));
			expect(screen.queryByText(QUESTION)).toBeNull();
		});

		it('saves nothing until a way is chosen', async () => {
			const asked = serving([workshop]);
			await open(lost(), asked);
			await submit('Save');

			expect((await screen.findByRole('alert')).textContent).toContain(
				'Choose how Rollcall reaches this printer.'
			);
			expect(put(asked)).toEqual([]);
			// Focus goes to the choice that is missing.
			await waitFor(() => expect(document.activeElement).toBe(way('Directly')));
		});

		it('says so when Directly is chosen, and asks for the address again', async () => {
			const asked = serving([workshop]);
			const onchange = await open(lost(), asked);
			await fireEvent.click(way('Directly'));

			// The address it had was one on the connector's network.
			const address = screen.getByLabelText('Address *') as HTMLInputElement;
			await waitFor(() => expect(address.value).toBe(''));
			await fireEvent.input(address, { target: { value: '192.168.1.60' } });
			await submit('Save');
			await waitFor(() => expect(onchange).toHaveBeenCalled());
			// It was on: choosing the way is what turns it on again, no second step.
			expect(put(asked)[0]).toMatchObject({
				host: '192.168.1.60',
				connector_id: null,
				direct: true,
				enabled: true
			});
		});

		it('keeps its address for another Rollcall Connector', async () => {
			const asked = serving([workshop]);
			const onchange = await open(lost(), asked);
			await fireEvent.click(way('Workshop'));
			await submit('Save');

			await waitFor(() => expect(onchange).toHaveBeenCalled());
			expect(put(asked)[0]).toMatchObject({
				host: 'voron.lan',
				connector_id: 'h1',
				direct: false,
				enabled: true
			});
		});

		const connected = () => screen.getByRole('checkbox', { name: /Connected/ }) as HTMLInputElement;

		it('opens with Connected ticked when it was on before its Rollcall Connector was removed', async () => {
			const asked = serving([workshop]);
			await open(lost(true), asked);

			expect(connected().checked).toBe(true);
		});

		it('opens with Connected unticked when its owner had turned it off before', async () => {
			const asked = serving([workshop]);
			const onchange = await open(lost(false), asked);

			expect(connected().checked).toBe(false);
			// Choosing a way doesn't turn on what its owner had turned off.
			await fireEvent.click(way('Workshop'));
			await submit('Save');
			await waitFor(() => expect(onchange).toHaveBeenCalled());
			expect(put(asked)[0]).toMatchObject({ connector_id: 'h1', enabled: false });
		});
	});
});

describe('PrinterConnection saving', () => {
	beforeEach(() => {
		hosting.hosted = false;
	});

	/** Opens the form, saves it as it is, and gives what the server was sent. */
	async function saved(c: PrinterConnectionType | null, open: string, submit: string) {
		const asked = fakeServer(() => c ?? connection());
		const onchange = vi.fn();
		render(PrinterConnection, { printer, connection: c, spools: [], onchange });
		await fireEvent.click(screen.getByRole('button', { name: open }));
		// Sent as it stands: what the fields hold isn't what's looked at here.
		await fireEvent.submit(screen.getByRole('button', { name: submit }).closest('form')!);
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		const put = asked.filter((a) => a.method === 'PUT');
		expect(put).toHaveLength(1);
		expect(put[0].path).toBe('/printers/p1/connection');
		return put[0].body as Record<string, unknown>;
	}

	it("sends back the Rollcall Connector a connection goes through, so that editing doesn't drop it", async () => {
		const through = connection({
			connector: { id: 'h1', name: 'Workshop' }
		} as unknown as Partial<PrinterConnectionType>);
		const body = await saved(through, 'Edit', 'Save');
		expect(body.connector_id).toBe('h1');
	});

	it('says no Rollcall Connector, and directly, for a connection without one', async () => {
		const direct = connection({ connector: null } as unknown as Partial<PrinterConnectionType>);
		const body = await saved(direct, 'Edit', 'Save');
		expect(body).toHaveProperty('connector_id', null);
		expect(body).toHaveProperty('direct', true);
	});

	it("doesn't give a Prusa connection saved without a user name one", async () => {
		const prusa = connection({
			kind: 'prusalink',
			host: '192.168.1.70',
			serial: null,
			username: null
		} as unknown as Partial<PrinterConnectionType>);
		const body = await saved(prusa, 'Edit', 'Save');
		expect(body).toHaveProperty('username', null);
	});

	it('says no Rollcall Connector, and directly, for a new connection', async () => {
		const body = await saved(null, '+ Connect this printer', 'Connect');
		expect(body).toHaveProperty('connector_id', null);
		expect(body).toHaveProperty('direct', true);
	});
});

describe('PrinterConnection on a hosted Rollcall', () => {
	beforeEach(() => {
		hosting.hosted = true;
	});
	afterEach(() => {
		hosting.hosted = false;
	});

	it('says how printers connect, and where a Rollcall Connector is added, while there is none', async () => {
		const asked = fakeServer(() => []);
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		expect(await screen.findByText(HOSTED_PRINTERS)).toBeTruthy();
		const link = screen.getByRole('link', { name: 'Settings › Apps and printers' });
		expect(link.getAttribute('href')).toMatch(/\/settings#spoolman$/);
		expect(screen.queryByRole('button', { name: '+ Connect this printer' })).toBeNull();
		expect(screen.queryByText(/follows it/)).toBeNull();
		// What's loaded by hand needs no connection: it stays.
		expect(screen.getByRole('heading', { name: "What's loaded" })).toBeTruthy();
		// Only the connectors are asked for.
		expect(asked).toEqual([{ method: 'GET', path: '/connectors', body: null }]);
	});

	it('says the same to an account that is not shown the Rollcall Connectors', async () => {
		fakeServer(() => refusal(403, 'forbidden', 'Not for you.'));
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		expect(await screen.findByText(HOSTED_PRINTERS)).toBeTruthy();
		expect(screen.queryByRole('button', { name: '+ Connect this printer' })).toBeNull();
	});

	it('offers to connect a printer once there is a Rollcall Connector, only through one', async () => {
		fakeServer(({ path }) => (path === '/connectors' ? [workshop] : { printers: [], notes: [] }));
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		await fireEvent.click(await screen.findByRole('button', { name: '+ Connect this printer' }));
		expect(screen.queryByText(HOSTED_PRINTERS)).toBeNull();
		const ways = screen.getByRole('radiogroup', { name: 'Connect through' });
		// The one connector there is, chosen already; a hosted Rollcall connects to no printer itself.
		expect(within(ways).getAllByRole('radio')).toHaveLength(1);
		expect(
			(within(ways).getByRole('radio', { name: 'Workshop' }) as HTMLInputElement).checked
		).toBe(true);
		expect(within(ways).queryByRole('radio', { name: 'Directly' })).toBeNull();
		// Nothing is scanned from a hosted Rollcall.
		expect(screen.getByRole('button', { name: 'Find printers' })).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Scan an address range' })).toBeNull();
	});

	it('leaves the Rollcall Connector to choose when there are several', async () => {
		fakeServer(({ path }) => (path === '/connectors' ? [workshop, garage] : null));
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		await fireEvent.click(await screen.findByRole('button', { name: '+ Connect this printer' }));
		const ways = screen.getByRole('radiogroup', { name: 'Connect through' });
		const radios = within(ways).getAllByRole('radio') as HTMLInputElement[];
		expect(radios).toHaveLength(2);
		expect(radios.some((r) => r.checked)).toBe(false);
	});

	it('trusts a new certificate of a printer that connects through a Rollcall Connector', async () => {
		const through = { ...refused(), connector: { id: 'h1', name: 'Workshop' } };
		const trusted = { ...through, certificate: NEW_KEY, new_certificate: null };
		const asked = fakeServer(({ path }) => (path === '/connectors' ? [workshop] : trusted));
		const { onchange } = show(through as unknown as PrinterConnectionType);

		expect(within(block()).getByText('0a1b 2c3d 4e5f 6071')).toBeTruthy();
		await ask();
		await yes();
		await waitFor(() => expect(onchange).toHaveBeenCalledWith(trusted));
		expect(asked.some((a) => a.path === '/printers/p1/connection/trust-certificate')).toBe(true);
	});

	it('shows the certificate key and the slots text of a printer that connects through a Rollcall Connector', () => {
		fakeServer(() => []);
		show(
			connection({
				certificate: OLD_KEY,
				connector: { id: 'h1', name: 'Workshop' },
				live: { state: 'offline', message: null, trays: [], ams: [], faults: [] }
			} as unknown as Partial<PrinterConnectionType>)
		);

		expect(screen.getByText(/Certificate key:/)).toBeTruthy();
		expect(screen.getByText('The slots show once the printer is connected.')).toBeTruthy();
		// The card names the connector beside the address.
		expect(screen.getByText(/192\.168\.1\.50 · through Workshop/)).toBeTruthy();
	});

	it('still offers to connect a printer when not hosted', () => {
		hosting.hosted = false;
		fakeServer(() => null);
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		expect(screen.getByRole('button', { name: '+ Connect this printer' })).toBeTruthy();
		expect(screen.queryByText(HOSTED_PRINTERS)).toBeNull();
	});

	it('opens a saved connection with the text and no fields, only to remove it, while there is no Rollcall Connector', async () => {
		const asked = fakeServer(({ path }) => (path === '/connectors' ? [] : { status: 204 }));
		const { onchange } = show(
			connection({
				live: { state: 'offline', message: null, trays: [], ams: [], faults: [] }
			} as unknown as Partial<PrinterConnectionType>)
		);

		await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
		expect(screen.getByText(HOSTED_PRINTERS)).toBeTruthy();
		expect(screen.queryByRole('textbox')).toBeNull();
		expect(screen.queryByRole('radiogroup')).toBeNull();
		expect(screen.queryByRole('checkbox')).toBeNull();
		expect(screen.queryByLabelText(/Access code/)).toBeNull();
		expect(screen.queryByRole('button', { name: 'Find printers' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
		expect(screen.getByRole('button', { name: 'Cancel' })).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: 'Remove connection…' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Remove connection' }));
		await waitFor(() => expect(onchange).toHaveBeenCalledWith(null));
		expect(asked.filter((a) => a.path !== '/connectors').map((a) => a.method)).toEqual(['DELETE']);
	});

	it('has no certificate to trust: the saved message is shown instead', () => {
		fakeServer(() => null);
		show({
			...refused(),
			live: { state: 'offline', message: HOSTED_PRINTERS, trays: [], ams: [], faults: [] }
		} as unknown as PrinterConnectionType);

		noTrustButton();
		expect(screen.queryByRole('group', { name: HEADING })).toBeNull();
		expect(screen.getByText(HOSTED_PRINTERS)).toBeTruthy();
	});

	it('says nothing about connecting on a saved connection, and keeps its address', () => {
		fakeServer(() => null);
		show(
			connection({
				certificate: OLD_KEY,
				live: { state: 'offline', message: HOSTED_PRINTERS, trays: [], ams: [], faults: [] }
			} as unknown as Partial<PrinterConnectionType>)
		);

		expect(screen.getByText(HOSTED_PRINTERS)).toBeTruthy();
		expect(screen.getByText(/192\.168\.1\.50/)).toBeTruthy();
		expect(screen.queryByText(/once the printer is connected/)).toBeNull();
		expect(screen.queryByText(/Certificate key:/)).toBeNull();
		expect(screen.queryByRole('button', { name: 'Help: Certificate key' })).toBeNull();
	});

	it('still says the slots show once connected when not hosted', () => {
		hosting.hosted = false;
		fakeServer(() => null);
		show(
			connection({
				certificate: OLD_KEY,
				live: { state: 'offline', message: null, trays: [], ams: [], faults: [] }
			} as unknown as Partial<PrinterConnectionType>)
		);

		expect(screen.getByText('The slots show once the printer is connected.')).toBeTruthy();
		expect(screen.getByText(/Certificate key:/)).toBeTruthy();
	});
});
