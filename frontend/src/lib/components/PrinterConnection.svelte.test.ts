// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Printer, PrinterConnection as PrinterConnectionType } from '#lib/api/types.ts';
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

	it("sends back the helper a connection goes through, so that editing doesn't drop it", async () => {
		const through = connection({
			helper: { id: 'h1', name: 'Workshop' }
		} as unknown as Partial<PrinterConnectionType>);
		const body = await saved(through, 'Edit', 'Save');
		expect(body.helper_id).toBe('h1');
	});

	it('says no helper for a connection without one', async () => {
		const direct = connection({ helper: null } as unknown as Partial<PrinterConnectionType>);
		const body = await saved(direct, 'Edit', 'Save');
		expect(body).toHaveProperty('helper_id', null);
	});

	it('says no helper for a new connection', async () => {
		const body = await saved(null, '+ Connect this printer', 'Connect');
		expect(body).toHaveProperty('helper_id', null);
	});
});

describe('PrinterConnection on a hosted Rollcall', () => {
	beforeEach(() => {
		hosting.hosted = true;
	});
	afterEach(() => {
		hosting.hosted = false;
	});

	it('says how printers connect, with nothing to connect one here', () => {
		const asked = fakeServer(() => null);
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		expect(screen.getByText(HOSTED_PRINTERS)).toBeTruthy();
		expect(screen.queryByRole('button', { name: '+ Connect this printer' })).toBeNull();
		expect(screen.queryByText(/follows it over your network/)).toBeNull();
		// What's loaded by hand needs no connection: it stays.
		expect(screen.getByRole('heading', { name: "What's loaded" })).toBeTruthy();
		expect(asked).toEqual([]);
	});

	it('still offers to connect a printer when not hosted', () => {
		hosting.hosted = false;
		fakeServer(() => null);
		render(PrinterConnection, { printer, connection: null, spools: [], onchange: vi.fn() });

		expect(screen.getByRole('button', { name: '+ Connect this printer' })).toBeTruthy();
		expect(screen.queryByText(HOSTED_PRINTERS)).toBeNull();
	});

	it('opens a saved connection with the text and no fields, only to remove it', async () => {
		const asked = fakeServer(() => ({ status: 204 }));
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
		expect(asked.map((a) => a.method)).toEqual(['DELETE']);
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
