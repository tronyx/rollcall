// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Printer, PrinterLive, PrinterTelemetry, Tray } from '#lib/api/types.ts';
import PrinterCard from './PrinterCard.svelte';

const printer = {
	id: 'p1',
	name: 'H3C',
	model: 'Bambu Lab H3C',
	nozzle_diameter_mm: 0.4,
	loaded: [
		{ slot: 0, name: 'Polymaker PETG Blue', color_hex: '#1E3A8A' },
		{ slot: 1, name: 'SUNLU TPU Black', color_hex: '#000000' }
	]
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
		faults: [],
		job: null,
		last_seen_at: null,
		message: null,
		print_state: null,
		progress: null,
		state: 'online',
		telemetry: { ...noTelemetry, ...t },
		trays: [],
		...over
	};
}

const tray = (slot: number, over: Partial<Tray> = {}): Tray => ({
	color_hex: '#16A34A',
	filament_type: 'PLA',
	label: `AMS 1 · slot ${slot + 1}`,
	name: null,
	position: slot,
	remain_pct: 97,
	slot,
	tag: null,
	unit: 0,
	...over
});

function card(l: PrinterLive | null) {
	return render(PrinterCard, {
		printer,
		live: l,
		kind: l ? 'bambu' : null,
		selected: false,
		itemCount: 3,
		fitted: [],
		maintenanceDue: 0,
		onselect: () => {},
		onedit: () => {},
		ondelete: () => {}
	});
}

describe('PrinterCard', () => {
	it('printing card shows job, time left and temperatures', () => {
		const { container } = card(
			live(
				{ job: 'flexy_ring', print_state: 'RUNNING', progress: 50 },
				{
					layer: 63,
					layers: 136,
					remaining_s: 3360,
					nozzles: [{ current_c: 220, target_c: 220 }]
				}
			)
		);
		const text = container.textContent ?? '';
		expect(text).toContain('flexy_ring');
		expect(text).toContain('50%');
		expect(text).toContain('63 / 136');
		expect(text).toContain('56m left');
		expect(text).toContain('220°');
		expect(
			screen.getAllByRole('progressbar').some((e) => e.getAttribute('aria-valuenow') === '50')
		).toBe(true);
	});

	it('unconnected card shows no empty tiles', () => {
		const { container } = card(null);
		const text = container.textContent ?? '';
		expect(screen.queryByRole('progressbar')).toBeNull();
		expect(text).not.toContain('Nozzle');
		expect(text).toContain('not connected');
		expect(text).toContain('Polymaker PETG Blue');
		expect(text).toContain('SUNLU TPU Black');
	});

	it('connected but empty telemetry', () => {
		const { container } = card(live({ print_state: 'IDLE' }));
		const text = container.textContent ?? '';
		expect(text).toContain('connected');
		expect(text).not.toContain('not connected');
		expect(text).not.toContain('Nozzle');
		expect(text).not.toContain('Bed');
	});

	it('offline card says why', () => {
		const { container } = card(live({ state: 'offline', message: 'Connection refused' }));
		expect(container.textContent).toContain('Connection refused');
	});

	it('active slot is marked', () => {
		const trays = [0, 1, 2, 3, 4, 5].map((s) => tray(s));
		card(live({ trays }, { active_slot: 5 }));
		expect(screen.getByLabelText(/^Slot 6,/).getAttribute('aria-current')).toBe('true');
		expect(screen.getByLabelText(/^Slot 1,/).getAttribute('aria-current')).toBeNull();
		expect(screen.getByLabelText('Slot 6, PLA, 97% left')).toBeTruthy();
	});

	it('shows the last print once it finished', () => {
		const { container } = card(live({ job: 'cable_clip', print_state: 'FINISH' }));
		const text = container.textContent ?? '';
		expect(text).toContain('Last print');
		expect(text).toContain('cable_clip');
		expect(text).toContain('Finished');
	});
});
