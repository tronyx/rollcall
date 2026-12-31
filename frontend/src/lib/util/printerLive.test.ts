import { describe, expect, it } from 'vitest';
import type { PrinterLive, PrinterTelemetry, Tray } from '#lib/api/types.ts';
import {
	activeNozzle,
	activeTray,
	cardMode,
	duration,
	finishAt,
	readouts,
	statusPill,
	temp
} from './printerLive.ts';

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
	color_hex: null,
	filament_type: 'PLA',
	label: `AMS 1 · slot ${slot + 1}`,
	name: null,
	position: slot,
	remain_pct: 74,
	slot,
	tag: null,
	unit: 0,
	...over
});

describe('duration', () => {
	it('shows minutes and hours', () => {
		expect(duration(59)).toBe('1m');
		expect(duration(3360)).toBe('56m');
		expect(duration(6000)).toBe('1h 40m');
		expect(duration(7200)).toBe('2h');
	});
});

describe('finishAt', () => {
	it('shows the time today', () => {
		const now = new Date(2026, 11, 29, 8, 0);
		expect(finishAt(65 * 60, now)).toMatch(/^09:05$/);
	});
	it('adds the weekday on another day', () => {
		const now = new Date(2026, 11, 29, 23, 0);
		const text = finishAt(10 * 3600 + 15 * 60, now);
		expect(text).toContain('09');
		expect(text).toContain('15');
		expect(text.length).toBeGreaterThan(5);
	});
});

describe('temp', () => {
	it('rounds to whole degrees', () => {
		expect(temp({ current_c: 219.9, target_c: 220 })).toBe('220°');
	});
});

describe('activeNozzle', () => {
	const h = [
		{ current_c: 200, target_c: 210 },
		{ current_c: 30, target_c: null }
	];
	it('is null without nozzles', () => {
		expect(activeNozzle(noTelemetry)).toBeNull();
	});
	it('takes the only nozzle', () => {
		expect(activeNozzle({ ...noTelemetry, nozzles: [h[0]] })).toEqual({ heater: h[0], tool: null });
	});
	it('takes the active tool', () => {
		expect(activeNozzle({ ...noTelemetry, nozzles: h, active_tool: 1 })).toEqual({
			heater: h[1],
			tool: 1
		});
	});
});

describe('activeNozzle fallback', () => {
	const two = [
		{ current_c: 200, target_c: 210 },
		{ current_c: 205, target_c: 215 }
	];
	it('falls back to the first nozzle without an active tool', () => {
		const t = { ...noTelemetry, nozzles: two };
		expect(activeNozzle(t)).toEqual({ heater: two[0], tool: 0 });
		expect(readouts(live({}, { nozzles: two }))[0].label).toBe('Nozzle · T0');
	});
	it('falls back when the active tool is out of range', () => {
		expect(activeNozzle({ ...noTelemetry, nozzles: two, active_tool: 5 })).toEqual({
			heater: two[0],
			tool: 0
		});
	});
});

describe('readouts', () => {
	it('is empty without telemetry', () => {
		expect(readouts(live())).toEqual([]);
	});
	it('names the tool when there are several nozzles', () => {
		const l = live(
			{},
			{
				nozzles: [
					{ current_c: 200, target_c: 210 },
					{ current_c: 205, target_c: 215 }
				],
				active_tool: 1
			}
		);
		expect(readouts(l)[0]).toEqual({
			key: 'nozzle',
			label: 'Nozzle · T1',
			value: '205°',
			target: '215°'
		});
	});
	it('lists nozzle, chamber, filament and bed in order', () => {
		const l = live(
			{ trays: [tray(1)] },
			{
				nozzles: [{ current_c: 220, target_c: 220 }],
				chamber: { current_c: 38, target_c: null },
				bed: { current_c: 60, target_c: 60 },
				active_slot: 1
			}
		);
		const r = readouts(l);
		expect(r.map((x) => x.key)).toEqual(['nozzle', 'chamber', 'filament', 'bed']);
		expect(r[0].label).toBe('Nozzle');
		expect(r[1].target).toBeNull();
		expect(r[2].value).toBe('PLA · 74%');
	});
	it('has no filament when the active slot is not listed', () => {
		expect(readouts(live({ trays: [tray(0)] }, { active_slot: 254 }))).toEqual([]);
	});
});

describe('activeTray', () => {
	it('finds the tray of the active slot', () => {
		const t = tray(2);
		expect(activeTray(live({ trays: [tray(0), t] }, { active_slot: 2 }))).toBe(t);
		expect(activeTray(live({ trays: [t] }))).toBeNull();
	});
});

describe('cardMode', () => {
	it('is unconnected without a connection', () => {
		expect(cardMode(null)).toBe('unconnected');
	});
	it('is offline when not online', () => {
		expect(cardMode(live({ state: 'offline' }))).toBe('offline');
		expect(cardMode(live({ state: 'connecting' }))).toBe('offline');
		expect(cardMode(live({ state: 'off' }))).toBe('offline');
	});
	it('follows what the printer does', () => {
		expect(cardMode(live())).toBe('idle');
		expect(cardMode(live({ print_state: 'RUNNING', busy: true, job: 'x' }))).toBe('printing');
		expect(cardMode(live({ print_state: 'PAUSE', busy: true, paused: true, job: 'x' }))).toBe(
			'paused'
		);
		expect(cardMode(live({ print_state: 'Printing from SD', busy: true }))).toBe('printing');
		expect(cardMode(live({ print_state: 'ATTENTION', busy: true, paused: true }))).toBe('paused');
		expect(cardMode(live({ print_state: 'RUNNING', job: 'x' }))).toBe('idle');
	});
});

describe('readouts filament label', () => {
	it('numbers a slot the printer gives no name', () => {
		const l = live({ trays: [tray(0), tray(1, { label: '' })] }, { active_slot: 1 });
		expect(readouts(l).find((r) => r.key === 'filament')?.label).toBe('Filament · Slot 2');
	});
});

describe('statusPill', () => {
	it('a turned-off connection is not connected, in the neutral tone', () => {
		expect(statusPill(live({ state: 'off' }))).toEqual(statusPill(null));
		expect(statusPill(live({ state: 'off' })).text).toBe('not connected');
	});
	it('names the other states', () => {
		expect(statusPill(live()).text).toBe('connected');
		expect(statusPill(live({ state: 'offline' })).text).toBe('offline');
		expect(statusPill(live({ state: 'connecting' })).text).toBe('connecting');
	});
});
