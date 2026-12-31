// @vitest-environment jsdom
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import type {
	AmsUnit,
	Printer,
	PrinterConnection,
	PrinterLive,
	PrinterTelemetry,
	Spool,
	Tray
} from '#lib/api/types.ts';
import PrinterStage from './PrinterStage.svelte';

vi.mock('$app/paths', () => ({
	asset: (p: string) => p,
	resolve: (p: string, params?: { id: string }) => (params ? p.replace('[id]', params.id) : p)
}));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const printer = {
	id: 'p1',
	name: 'H3C',
	model: 'Bambu Lab H3C',
	nozzle_diameter_mm: 0.4,
	extra_nozzles: [],
	hardened_nozzle: false,
	power_w: null,
	build_x_mm: 256,
	build_y_mm: 256,
	build_z_mm: 256,
	photo_url: null,
	loaded: [{ slot: 0, name: 'Polymaker PETG Blue', color_hex: '#1E3A8A', spool_id: 's1' }]
} as unknown as Printer;

const noTelemetry: PrinterTelemetry = {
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
};

function live(over: Partial<PrinterLive> = {}, t: Partial<PrinterTelemetry> = {}): PrinterLive {
	return {
		ams: [],
		busy: false,
		faults: [],
		job: null,
		last_seen_at: null,
		message: null,
		paused: false,
		print_state: null,
		progress: null,
		state: 'online',
		telemetry: { ...noTelemetry, ...t },
		trays: [],
		...over
	};
}

function connection(
	l: PrinterLive,
	slots: PrinterConnection['slots'] = [],
	kind: PrinterConnection['kind'] = 'bambu'
): PrinterConnection {
	return {
		kind,
		live: l,
		slots,
		printer_id: 'p1'
	} as unknown as PrinterConnection;
}

// Eight slots over two AMS units; the printer gives them no names, so they are numbered.
const tray = (slot: number, over: Partial<Tray> = {}): Tray => ({
	color_hex: '#16A34A',
	filament_type: 'PLA',
	label: '',
	name: null,
	position: slot % 4,
	remain_pct: 80,
	slot,
	tag: null,
	unit: Math.floor(slot / 4),
	...over
});
const trays = [0, 1, 2, 3, 4, 5, 6, 7].map((s) =>
	s === 5
		? tray(s, { name: 'PLA Basic', color_hex: '#38BDF8', remain_pct: 97, tag: 'A1F3B2C49C' })
		: tray(s)
);
const ams: AmsUnit[] = [
	{ unit: 0, label: 'AMS 1', humidity_pct: 33, humidity_level: 2, temperature_c: 31 },
	{ unit: 1, label: 'AMS 2', humidity_pct: 28, humidity_level: 1, temperature_c: null }
];

const spool = {
	id: 's214',
	brand_name: 'Bambu Lab',
	material_code: 'PLA',
	product_name: 'PLA Basic',
	color_name: 'Cyan',
	label_code: '214',
	remaining_weight_g: 972,
	initial_weight_g: 1000
} as unknown as Spool;

function stage(c: PrinterConnection | null, spools: Spool[] = []) {
	return render(PrinterStage, { printer, connection: c, spools });
}

describe('PrinterStage', () => {
	it('stage shows readout tiles only for reported data', () => {
		const { container } = stage(
			connection(
				live(
					{},
					{ nozzles: [{ current_c: 220, target_c: 220 }], bed: { current_c: 55, target_c: 55 } }
				)
			)
		);
		const text = container.textContent ?? '';
		expect(text).toContain('Nozzle');
		expect(text).toContain('Bed');
		expect(text).not.toContain('Chamber');
	});

	it('two-nozzle printer labels the active tool', () => {
		const { container } = stage(
			connection(
				live(
					{},
					{
						nozzles: [
							{ current_c: 150, target_c: null },
							{ current_c: 220, target_c: 220 }
						],
						active_tool: 1
					}
				)
			)
		);
		expect(container.textContent).toContain('Nozzle · T1');
	});

	it('slot rail groups by unit with humidity', () => {
		stage(connection(live({ trays, ams }, { active_slot: 5 })));
		const first = screen.getByRole('group', { name: 'AMS 1' });
		const second = screen.getByRole('group', { name: 'AMS 2' });
		expect(first.textContent).toContain('33%');
		expect(first.textContent).toContain('31°');
		expect(second.textContent).toContain('28%');
		expect(within(first).getAllByRole('button')).toHaveLength(4);
		expect(within(second).getAllByRole('button')).toHaveLength(4);
		expect(screen.getByRole('button', { name: /^Slot 6,/ }).getAttribute('aria-current')).toBe(
			'true'
		);
	});

	it('one-slot units share a row instead of each taking a line', () => {
		const hts: AmsUnit[] = [0, 1, 2].map((u) => ({
			unit: 128 + u,
			label: `AMS HT ${u + 1}`,
			humidity_pct: null,
			humidity_level: null,
			temperature_c: null
		}));
		const one = [0, 1, 2].map((u) => tray(u, { unit: 128 + u, position: 0 }));
		stage(connection(live({ trays: one, ams: hts })));
		const units = [1, 2, 3].map((n) => screen.getByRole('group', { name: `AMS HT ${n}` }));
		const row = units[0].parentElement!;
		expect(units.every((u) => u.parentElement === row)).toBe(true);
		expect(row.className).toContain('flex-wrap');
	});

	it('clicking a slot opens its details with the linked spool', async () => {
		stage(connection(live({ trays, ams }, { active_slot: 5 }), [{ slot: 5, spool_id: 's214' }]), [
			spool
		]);
		await fireEvent.click(screen.getByRole('button', { name: /^Slot 6,/ }));
		const dialog = screen.getByRole('dialog');
		const text = dialog.textContent ?? '';
		expect(text).toContain('PLA Basic');
		expect(text).toContain('97%');
		expect(text).toContain('972 g');
		expect(text).toContain('AMS 2 · 28% humidity');
		expect(within(dialog).getByRole('link').getAttribute('href')).toBe('/spools/s214');
	});

	it('unconnected printer shows a connect hint and no job banner', () => {
		const { container } = stage(null);
		const text = container.textContent ?? '';
		expect(text).toContain('Connect it below');
		expect(text).toContain('not connected');
		expect(text).toContain('Polymaker PETG Blue');
		expect(screen.queryByRole('progressbar')).toBeNull();
	});

	it('printing shows the job banner with its details and faults', () => {
		const { container } = stage(
			connection(
				live(
					{
						job: 'flexy_ring_v2_round',
						print_state: 'RUNNING',
						busy: true,
						progress: 50,
						faults: [{ code: 'HMS_1', text: 'The AMS is out of filament.' }]
					},
					{ layer: 63, layers: 136, elapsed_s: 3540, remaining_s: 3360, speed: 'Standard' }
				)
			)
		);
		const text = container.textContent ?? '';
		expect(text).toContain('flexy_ring_v2_round');
		expect(text).toContain('50%');
		expect(text).toContain('59m');
		expect(text).toContain('56m');
		expect(text).toContain('63 / 136');
		expect(text).toContain('Standard');
		expect(text).toContain('1 fault');
		expect(text).toContain('The AMS is out of filament.');
		// The banner says it; the pill stays as on the card.
		expect(text).toContain('connected');
		expect(text).not.toContain('printing');
		expect(
			screen.getAllByRole('progressbar').some((e) => e.getAttribute('aria-valuenow') === '50')
		).toBe(true);
	});

	it('says when the printer was last seen', () => {
		const now = new Date();
		const { container } = stage(
			connection(live({ last_seen_at: new Date(now.getTime() - 3 * 60_000).toISOString() }))
		);
		expect(container.textContent).toContain('seen 3 min ago');
	});
	it('a printer with only a nozzle and a bed gets the drawing', () => {
		const { container } = stage(
			connection(
				live(
					{},
					{ nozzles: [{ current_c: 215, target_c: 215 }], bed: { current_c: 60, target_c: 60 } }
				),
				[],
				'prusalink'
			)
		);
		const leaders = container.querySelector('svg[viewBox="0 0 288 256"]');
		expect(leaders).not.toBeNull();
		// One line from each side, both at the middle of the drawing.
		const paths = [...(leaders?.querySelectorAll('path') ?? [])].map((x) => x.getAttribute('d'));
		expect(paths).toHaveLength(2);
		expect(paths.every((d) => d?.includes(' 128 '))).toBe(true);
		expect(screen.queryAllByRole('group')).toHaveLength(0);
	});

	it("shows the maker's photo of a known model, live or offline", () => {
		const photo = (c: Element) => c.querySelector('img[src*="bambu-lab-h3c"]');
		const on = stage(
			connection(live({}, { nozzles: [{ current_c: 215, target_c: 215 }] }), [], 'bambu')
		);
		expect(photo(on.container)).not.toBeNull();
		on.unmount();
		expect(photo(stage(null).container)).not.toBeNull();
	});

	it('a connected printer with nothing to show has no stage', () => {
		const { container } = stage(connection(live()));
		expect(container.querySelector('svg[viewBox="0 0 288 256"]')).toBeNull();
		expect(container.textContent).not.toContain('Nozzle');
	});

	it('the rail gives the humidity level when the unit has no percent', () => {
		stage(
			connection(
				live({
					trays: trays.slice(0, 4),
					ams: [{ ...ams[0], humidity_pct: null, humidity_level: 3, temperature_c: null }]
				})
			)
		);
		// The unit's heading, above its slots.
		const head = screen.getByRole('group', { name: 'AMS 1' }).firstElementChild;
		expect(head?.textContent?.replace(/\s+/g, ' ')).toContain('humidity level 3 of 5');
		expect(head?.textContent).not.toContain('%');
	});

	it('closes the pop-up for good when its slot goes away', async () => {
		const c = connection(live({ trays, ams }, { active_slot: 5 }));
		const { rerender } = stage(c);
		await fireEvent.click(screen.getByRole('button', { name: /^Slot 6,/ }));
		expect((screen.getByRole('dialog') as HTMLDialogElement).open).toBe(true);

		await rerender({ printer, connection: connection(live({ trays: trays.slice(0, 4), ams })) });
		expect((screen.getByRole('dialog', { hidden: true }) as HTMLDialogElement).open).toBe(false);

		// The printer reports it again: the pop-up stays shut.
		await rerender({ printer, connection: c });
		expect((screen.getByRole('dialog', { hidden: true }) as HTMLDialogElement).open).toBe(false);
	});

	it('closes the pop-up when another printer is picked', async () => {
		const c = connection(live({ trays, ams }, { active_slot: 5 }));
		const { rerender } = stage(c);
		await fireEvent.click(screen.getByRole('button', { name: /^Slot 6,/ }));
		expect((screen.getByRole('dialog') as HTMLDialogElement).open).toBe(true);

		// Another printer with the same slots.
		await rerender({ printer: { ...printer, id: 'p2', name: 'X1C' }, connection: c });
		expect((screen.getByRole('dialog', { hidden: true }) as HTMLDialogElement).open).toBe(false);
	});

	it('an offline printer says why and when it was last seen, once', () => {
		const { container } = stage(
			connection(
				live({
					state: 'offline',
					message: 'Connection refused.',
					last_seen_at: new Date(Date.now() - 3 * 60_000).toISOString()
				})
			)
		);
		const text = container.textContent ?? '';
		expect(text).toContain('Connection refused.');
		expect(text).toContain('Last seen');
		expect(text).not.toContain('seen 3 min ago');
		expect(text).toContain('offline');
	});

	it('a connecting printer says so', () => {
		const { container } = stage(
			connection(live({ state: 'connecting', message: 'Connection refused.' }))
		);
		const text = container.textContent ?? '';
		expect(text).toContain('Connecting…');
		expect(text).not.toContain('Connection refused.');
	});
	it('a turned-off connection shows as not connected', () => {
		const off = {
			...connection(live({ state: 'off', message: 'Turned off.' })),
			enabled: false
		};
		const { container } = stage(off);
		const text = container.textContent ?? '';
		expect(text).toContain('Connect it below');
		expect(text).toContain('not connected');
		expect(text).not.toContain('Connecting');
	});
});
