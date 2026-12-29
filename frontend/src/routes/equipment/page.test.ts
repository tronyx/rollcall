// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Equipment } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
// What the page does after a navigation, kept so a test can run it.
const nav = vi.hoisted(() => ({ after: [] as ((n: { type: string }) => void)[] }));
vi.mock('$app/navigation', () => ({
	replaceState: vi.fn(),
	goto: vi.fn(),
	afterNavigate: (f: (n: { type: string }) => void) => nav.after.push(f)
}));
// The page's address, which a test can change.
const address = vi.hoisted(() => ({ url: new URL('http://rollcall.test/equipment') }));
vi.mock('$app/state', () => ({
	page: {
		get url() {
			return address.url;
		},
		state: {}
	}
}));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const { default: Page } = await import('./+page.svelte');

function item(over: Partial<Equipment>): Equipment {
	return {
		id: 'e1',
		category: 'equipment',
		kind: 'Nozzle',
		name: 'Brass 0.4',
		brand_id: null,
		brand_name: null,
		printer_id: null,
		printer_name: null,
		model: null,
		quantity: 3,
		keep_at_least: null,
		running_low: false,
		retired: false,
		acquisition: 'bought',
		acquired_on: null,
		acquired_from: null,
		price: null,
		currency: 'USD',
		discounted: false,
		discount_note: null,
		notes: null,
		nozzle_diameter_mm: null,
		plate_surface: null,
		nozzle_hardened: null,
		installed: false,
		created_at: '2026-12-01T00:00:00Z',
		updated_at: '2026-12-01T00:00:00Z',
		photo_url: null,
		...over
	} as Equipment;
}

const items = [
	item({
		id: 'low1',
		name: 'Low nozzle',
		printer_id: 'p1',
		printer_name: 'X1C',
		quantity: 1,
		keep_at_least: 2,
		running_low: true
	}),
	item({
		id: 'low2',
		name: 'Low plate',
		category: 'accessory',
		printer_id: 'p2',
		printer_name: 'Mini',
		quantity: 0,
		keep_at_least: 1,
		running_low: true
	}),
	item({ id: 'fine', name: 'Plenty of wipes', category: 'accessory' })
];

function serve() {
	fakeServer(({ path }) => {
		if (path.startsWith('/equipment?')) return items;
		if (path === '/settings') return { default_currency: 'USD' };
		return [];
	});
}

function goTo(url: string) {
	address.url = new URL(url, 'http://rollcall.test');
	for (const f of nav.after) f({ type: 'link' });
	flushSync();
}

afterEach(() => {
	vi.unstubAllGlobals();
	nav.after = [];
	address.url = new URL('http://rollcall.test/equipment');
});

describe('the equipment page', () => {
	it('counts the items running low that the printer filter would show', async () => {
		address.url = new URL('http://rollcall.test/equipment?printer=p1');
		serve();
		render(Page);
		expect(await screen.findByRole('button', { name: /\b1 item running low/ })).toBeTruthy();
	});

	it('follows the address when a link leads to the page it is on', async () => {
		address.url = new URL('http://rollcall.test/equipment?low=1');
		serve();
		render(Page);
		expect(await screen.findByText('Low nozzle')).toBeTruthy();
		expect(screen.queryByText('Plenty of wipes')).toBeNull();

		// The menu's link to the same page, without low=1: everything shows again.
		goTo('/equipment');
		await waitFor(() => expect(screen.getByText('Plenty of wipes')).toBeTruthy());
		expect(screen.getByRole('button', { name: /2 items running low/ })).toBeTruthy();

		// The search typed goes too, as on a fresh visit.
		await fireEvent.input(screen.getByRole('searchbox', { name: 'Search equipment' }), {
			target: { value: 'wipes' }
		});
		await waitFor(() => expect(screen.queryByText('Low nozzle')).toBeNull());
		goTo('/equipment');
		await waitFor(() => expect(screen.getByText('Low nozzle')).toBeTruthy());
		expect(
			(screen.getByRole('searchbox', { name: 'Search equipment' }) as HTMLInputElement).value
		).toBe('');

		// A notification's link turns it back on.
		goTo('/equipment?low=1');
		await waitFor(() => expect(screen.queryByText('Plenty of wipes')).toBeNull());
		expect(screen.getByText('Low plate')).toBeTruthy();
	});
});

describe('the equipment page polls its printers', () => {
	const printer = {
		id: 'p1',
		name: 'H3C',
		model: 'Bambu Lab H3C',
		nozzle_diameter_mm: 0.4,
		extra_nozzles: [],
		hardened_nozzle: false,
		is_default: false,
		loaded: [],
		photo_url: null
	};
	function connection(printState: string) {
		return {
			printer_id: 'p1',
			kind: 'bambu',
			enabled: true,
			host: '192.168.1.20',
			slots: [],
			live: {
				ams: [],
				faults: [],
				busy: printState === 'RUNNING',
				job: 'flexy_ring',
				last_seen_at: null,
				message: null,
				paused: false,
				print_state: printState,
				progress: 50,
				state: 'online',
				telemetry: {
					active_slot: null,
					active_tool: null,
					bed: null,
					chamber: null,
					elapsed_s: null,
					layer: null,
					layers: null,
					nozzles: [],
					remaining_s: null,
					speed: null
				},
				trays: []
			}
		};
	}

	afterEach(() => vi.useRealTimers());

	it("opens a printer's details in a dialog from its card, not by selecting it", async () => {
		address.url = new URL('http://rollcall.test/equipment?printer=p1');
		fakeServer(({ path }) => {
			if (path === '/printers') return [printer];
			if (path === '/printer-connections') return [connection('RUNNING')];
			if (path === '/settings') return { default_currency: 'USD' };
			return [];
		});
		render(Page);
		const button = await screen.findByRole('button', { name: 'View details of H3C' });
		// Selected, but its details stay shut.
		expect(screen.queryByRole('heading', { name: 'H3C', level: 2 })).toBeNull();
		await fireEvent.click(button);
		const dialog = screen.getByRole('dialog', { name: 'Printer details' });
		expect(dialog.contains(screen.getByRole('heading', { name: 'H3C', level: 2 }))).toBe(true);
		expect(dialog.textContent).toContain('Maintenance');
		await fireEvent.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]);
		expect(screen.queryByRole('heading', { name: 'H3C', level: 2 })).toBeNull();
	});

	it('every 5 s while the printer whose details are open prints, else every 10 s', async () => {
		vi.useFakeTimers();
		let state = 'RUNNING';
		const asked = fakeServer(({ path }) => {
			if (path === '/printers') return [printer];
			if (path === '/printer-connections') return [connection(state)];
			if (path === '/settings') return { default_currency: 'USD' };
			return [];
		});
		const polls = () => asked.filter((a) => a.path === '/printer-connections').length;
		render(Page);
		await vi.advanceTimersByTimeAsync(0);
		await fireEvent.click(screen.getByRole('button', { name: 'View details of H3C' }));
		const first = polls();
		expect(first).toBe(1);

		await vi.advanceTimersByTimeAsync(5_000);
		expect(polls()).toBe(first + 1);

		// It finished: back to every 10 s.
		state = 'FINISH';
		await vi.advanceTimersByTimeAsync(5_000);
		expect(polls()).toBe(first + 2);
		await vi.advanceTimersByTimeAsync(5_000);
		expect(polls()).toBe(first + 2);
		await vi.advanceTimersByTimeAsync(5_000);
		expect(polls()).toBe(first + 3);
	});
});
