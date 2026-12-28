import { describe, expect, it } from 'vitest';
import {
	activity,
	amsAir,
	amsUnitLabel,
	amsUnitOf,
	estimateNote,
	slotLabel,
	slotTrays
} from '#lib/util/printerSlots.ts';
import type { PrinterConnection, PrinterLive } from '#lib/api/types.ts';

describe('AMS units', () => {
	it('reads the unit and place out of a slot number', () => {
		expect(amsUnitOf(0)).toEqual({ unit: 0, position: 0 });
		expect(amsUnitOf(6)).toEqual({ unit: 1, position: 2 });
		expect(amsUnitOf(128)).toEqual({ unit: 128, position: 0 });
		expect(amsUnitOf(254)).toBeNull();
	});

	it('names units and slots the way the printer card does', () => {
		expect(amsUnitLabel(1)).toBe('AMS 2');
		expect(amsUnitLabel(129)).toBe('AMS HT 2');
		expect(slotLabel('bambu', 6)).toBe('AMS 2 · slot 3');
		expect(slotLabel('bambu', 128)).toBe('AMS HT 1');
		expect(slotLabel('bambu', 254)).toBe('External spool');
		expect(slotLabel('bambu', 255)).toBe('External spool 2');
		expect(slotLabel('octoprint', 1)).toBe('Tool T1');
	});

	it('keeps a slot with a spool the printer does not report now', () => {
		const c = {
			kind: 'bambu',
			live: { trays: [] },
			slots: [{ slot: 5, spool_id: 'a' }]
		} as unknown as PrinterConnection;
		expect(slotTrays(c)).toMatchObject([
			{ slot: 5, label: 'AMS 2 · slot 2', unit: 1, position: 1 }
		]);
	});

	it('says what the air in a unit is like', () => {
		const unit = { unit: 0, label: 'AMS 1', humidity_pct: null, humidity_level: null };
		expect(amsAir({ ...unit, humidity_pct: 38, humidity_level: 2, temperature_c: 25.44 })).toBe(
			'38% humidity (level 2 of 5), 25.4 °C'
		);
		expect(amsAir({ ...unit, humidity_level: 4, temperature_c: null })).toBe(
			'humidity level 4 of 5'
		);
		expect(amsAir({ ...unit, temperature_c: null })).toBe('');
	});
});

describe('estimateNote', () => {
	it('says where an estimate comes from', () => {
		expect(
			estimateNote({ grams: null, estimated_grams: 30, printer_slot_label: 'AMS 2 · slot 3' })
		).toMatch(/^About 30 g, estimated from how much the AMS says/);
		expect(
			estimateNote({ grams: null, estimated_grams: 6.65, printer_slot_label: 'Tool T0' })
		).toMatch(/^About 6.7 g, worked out from the printer's own numbers/);
	});

	it('has nothing to say once the grams are known, or without an estimate', () => {
		expect(
			estimateNote({ grams: 12, estimated_grams: 30, printer_slot_label: 'AMS 1 · slot 1' })
		).toBeNull();
		expect(estimateNote({ grams: null, estimated_grams: null })).toBeNull();
		expect(estimateNote({ grams: null })).toBeNull();
	});
});

describe('what the printer is doing', () => {
	const live = (over: Partial<PrinterLive>): PrinterLive => ({
		state: 'online',
		message: null,
		print_state: null,
		busy: false,
		paused: false,
		job: null,
		progress: null,
		trays: [],
		ams: [],
		faults: [],
		last_seen_at: null,
		telemetry: {
			nozzles: [],
			active_tool: null,
			bed: null,
			chamber: null,
			layer: null,
			layers: null,
			elapsed_s: null,
			remaining_s: null,
			speed: null,
			active_slot: null
		},
		...over
	});

	it('reads OctoPrint as it words its states', () => {
		expect(
			activity(live({ print_state: 'Printing', busy: true, job: 'whistle', progress: 23 })).text
		).toBe('Printing whistle, 23%');
		expect(activity(live({ print_state: 'Operational', job: 'whistle' })).text).toBe('Idle');
	});

	it('says when OctoPrint has no printer to talk to', () => {
		expect(activity(live({ print_state: 'Offline' })).text).toBe('OctoPrint has no printer');
	});

	it('goes by what the server says, not the state name', () => {
		const sd = activity(
			live({ print_state: 'Printing from SD', busy: true, job: 'whistle', progress: 40 })
		);
		expect(sd).toEqual({ printing: true, paused: false, text: 'Printing whistle, 40%' });
		const waiting = activity(live({ print_state: 'ATTENTION', busy: true, paused: true }));
		expect(waiting).toEqual({ printing: true, paused: true, text: 'Paused' });
		expect(activity(live({ print_state: 'RUNNING', job: 'whistle' })).printing).toBe(false);
		expect(activity(live({ busy: true, progress: 5 })).text).toBe('Printing, 5%');
	});
});
