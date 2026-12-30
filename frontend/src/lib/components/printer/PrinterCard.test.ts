// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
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
	it("keeps the drawing, not the maker's photo, on the card", async () => {
		const { container } = card(null);
		await waitFor(() => expect(container.querySelector('svg')).not.toBeNull());
		expect(container.querySelector('img[src*=".webp"]')).toBeNull();
	});

	it('opens its details from its own button, not by selecting it', async () => {
		const onselect = vi.fn();
		const ondetails = vi.fn();
		render(PrinterCard, {
			printer,
			live: null,
			kind: null,
			selected: false,
			itemCount: 0,
			fitted: [],
			maintenanceDue: 0,
			onselect,
			ondetails,
			onedit: () => {},
			ondelete: () => {}
		});
		await fireEvent.click(screen.getByRole('button', { name: 'View details of H3C' }));
		expect(ondetails).toHaveBeenCalledOnce();
		expect(onselect).not.toHaveBeenCalled();
	});

	it('printing card shows job, time left and temperatures', () => {
		const { container } = card(
			live(
				{ job: 'flexy_ring', print_state: 'RUNNING', busy: true, progress: 50 },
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
		// The job panel says it; no "printing 50%" pill.
		expect(text).not.toContain('printing');
		expect(
			screen.getAllByRole('progressbar').some((e) => e.getAttribute('aria-valuenow') === '50')
		).toBe(true);
	});

	it('an OctoPrint print from the SD card shows as printing', () => {
		const { container } = card(
			live({ job: 'whistle', print_state: 'Printing from SD', busy: true, progress: 40 })
		);
		const text = container.textContent ?? '';
		expect(text).toContain('whistle');
		expect(text).toContain('40%');
		expect(text).not.toContain('Last print');
		expect(
			screen.getAllByRole('progressbar').some((e) => e.getAttribute('aria-valuenow') === '40')
		).toBe(true);
	});

	it('a Prusa print waiting on the person shows as paused', () => {
		const { container } = card(
			live({ job: 'whistle', print_state: 'ATTENTION', busy: true, paused: true, progress: 40 })
		);
		const text = container.textContent ?? '';
		expect(text).toContain('whistle');
		expect(text).toContain('Paused');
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
		expect(screen.getByLabelText(/^AMS 1 · slot 6,/).getAttribute('aria-current')).toBe('true');
		expect(screen.getByLabelText(/^AMS 1 · slot 1,/).getAttribute('aria-current')).toBeNull();
		expect(screen.getByLabelText('AMS 1 · slot 6, PLA, 97% left')).toBeTruthy();
	});

	it('numbers a slot the printer gives no name', () => {
		card(live({ trays: [tray(0), tray(1, { label: '' })] }));
		expect(screen.getByLabelText('Slot 2, PLA, 97% left')).toBeTruthy();
	});

	it('draws a full ring when the printer does not know what is left', () => {
		card(live({ trays: [tray(0, { remain_pct: null })] }));
		const ring = screen.getByLabelText('AMS 1 · slot 1, PLA');
		expect(ring.getAttribute('aria-valuenow')).toBeNull();
		expect(ring.querySelector('[data-fill]')?.getAttribute('data-fill')).toBe('100');
		expect(ring.className).not.toContain('border-dashed');
	});

	it('draws an empty slot dashed', () => {
		card(live({ trays: [tray(0, { color_hex: null, filament_type: null, remain_pct: null })] }));
		const ring = screen.getByLabelText('AMS 1 · slot 1, empty');
		expect(ring.className).toContain('border-dashed');
		expect(ring.querySelector('[data-fill]')).toBeNull();
	});

	it('paused card says so in the job panel', () => {
		const { container } = card(
			live(
				{ job: 'flexy_ring', print_state: 'PAUSE', busy: true, paused: true, progress: 40 },
				{ layer: 2, layers: 9 }
			)
		);
		const text = container.textContent ?? '';
		expect(text).toContain('Paused');
		expect(text).toContain('Layer 2 / 9');
	});

	it('unknown progress leaves the ring without a value', () => {
		const { container } = card(live({ job: 'flexy_ring', print_state: 'RUNNING', busy: true }));
		const rings = screen.getAllByRole('progressbar');
		expect(rings).toHaveLength(1);
		expect(rings[0].getAttribute('aria-valuenow')).toBeNull();
		expect(container.textContent).not.toContain('%');
	});

	it('idle card with a state that is not an end shows no last print', () => {
		const { container } = card(live({ job: 'cable_clip', print_state: 'IDLE' }));
		expect(container.textContent).not.toContain('Last print');
	});

	it('drops the kind when the model already says it', () => {
		const { container } = card(live());
		expect(container.textContent).toContain('Bambu Lab H3C');
		expect(container.textContent).not.toContain('Bambu Lab H3C · Bambu Lab');
		const other = render(PrinterCard, {
			printer: { ...printer, id: 'p2', model: 'Creality K1' },
			live: live(),
			kind: 'moonraker',
			selected: false,
			itemCount: 0,
			fitted: [],
			maintenanceDue: 0,
			onselect: () => {},
			onedit: () => {},
			ondelete: () => {}
		});
		expect(other.container.textContent).toContain('Creality K1 · Moonraker');
	});

	it('a connecting printer says so and is not greyed', () => {
		const { container } = card(live({ state: 'connecting', message: 'Connection refused' }));
		expect(container.textContent).toContain('Connecting…');
		expect(container.textContent).not.toContain('Connection refused');
		expect(container.querySelector('.grayscale')).toBeNull();
	});

	it('greys an offline printer', () => {
		const { container } = card(live({ state: 'offline', message: 'Connection refused' }));
		expect(container.querySelector('.grayscale')).not.toBeNull();
	});

	it.each([
		['FINISH', 'Finished'],
		['FINISHED', 'Finished'],
		['complete', 'Finished'],
		['STOPPED', 'Cancelled'],
		['cancelled', 'Cancelled'],
		['FAILED', 'Failed']
	])('shows how the last print ended: %s', (state, text) => {
		const { container } = card(live({ job: 'cable_clip', print_state: state }));
		expect(container.textContent).toContain('Last print');
		expect(container.textContent).toContain(text);
	});

	it('shows the last print once it finished', () => {
		const { container } = card(live({ job: 'cable_clip', print_state: 'FINISH' }));
		const text = container.textContent ?? '';
		expect(text).toContain('Last print');
		expect(text).toContain('cable_clip');
		expect(text).toContain('Finished');
	});
	it('gives screen readers one progress bar while the job bar shows', () => {
		card(live({ job: 'flexy_ring', print_state: 'RUNNING', busy: true, progress: 50 }));
		const bars = screen.getAllByRole('progressbar', { name: 'Print progress' });
		expect(bars).toHaveLength(1);
		expect(bars[0].getAttribute('aria-valuenow')).toBe('50');
	});
});
