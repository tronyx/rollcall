import type { Heater, PrinterLive, PrinterTelemetry, Tray } from '#lib/api/types.ts';
import { activity } from '#lib/util/printerSlots.ts';

/** A time left: "1m" at the least, "56m", "1h 40m". */
export function duration(seconds: number): string {
	const m = Math.max(1, Math.round(seconds / 60));
	if (m < 60) return `${m}m`;
	const h = Math.floor(m / 60);
	return m % 60 ? `${h}h ${m % 60}m` : `${h}h`;
}

const hhmm = new Intl.DateTimeFormat(undefined, {
	hour: '2-digit',
	minute: '2-digit',
	hourCycle: 'h23'
});
const dayAndTime = new Intl.DateTimeFormat(undefined, {
	weekday: 'short',
	hour: '2-digit',
	minute: '2-digit',
	hourCycle: 'h23'
});

/** When a print ends, in local time: "14:05", or "Tue 09:15" on another day. */
export function finishAt(remainingS: number, now: Date): string {
	const end = new Date(now.getTime() + remainingS * 1000);
	const today = end.toDateString() === now.toDateString();
	return (today ? hhmm : dayAndTime).format(end);
}

/** A heater's temperature in whole degrees: "220°". */
export function temp(h: Heater): string {
	return `${Math.round(h.current_c)}°`;
}

/** The nozzle that is printing; the only one, or the active tool's. */
export function activeNozzle(t: PrinterTelemetry): { heater: Heater; tool: number | null } | null {
	if (t.nozzles.length === 0) return null;
	const tool = t.active_tool;
	const heater = tool != null ? t.nozzles[tool] : undefined;
	if (heater) return { heater, tool };
	// No tool reported, or one we have no heater for: show the first nozzle.
	if (t.nozzles.length === 1) return { heater: t.nozzles[0], tool: null };
	return { heater: t.nozzles[0], tool: 0 };
}

/** The slot the printer is printing from, when it lists that slot. */
export function activeTray(l: PrinterLive): Tray | null {
	const slot = l.telemetry.active_slot;
	if (slot == null) return null;
	return l.trays.find((t) => t.slot === slot) ?? null;
}

export type Readout = {
	key: 'nozzle' | 'bed' | 'chamber' | 'filament';
	label: string;
	value: string;
	target: string | null;
};

function heaterReadout(key: 'nozzle' | 'bed' | 'chamber', label: string, h: Heater): Readout {
	return {
		key,
		label,
		value: temp(h),
		target: h.target_c != null ? temp({ ...h, current_c: h.target_c }) : null
	};
}

/** The tiles to show, in order, only those the printer has data for. */
export function readouts(l: PrinterLive): Readout[] {
	const t = l.telemetry;
	const out: Readout[] = [];
	const nozzle = activeNozzle(t);
	if (nozzle) {
		const label =
			t.nozzles.length > 1 && nozzle.tool != null ? `Nozzle · T${nozzle.tool}` : 'Nozzle';
		out.push(heaterReadout('nozzle', label, nozzle.heater));
	}
	if (t.chamber) out.push(heaterReadout('chamber', 'Chamber', t.chamber));
	const tray = activeTray(l);
	if (tray) {
		const parts = [tray.filament_type ?? 'Filament'];
		if (tray.remain_pct != null) parts.push(`${tray.remain_pct}%`);
		out.push({
			key: 'filament',
			label: `Filament · ${tray.label}`,
			value: parts.join(' · '),
			target: null
		});
	}
	if (t.bed) out.push(heaterReadout('bed', 'Bed', t.bed));
	return out;
}

export type CardMode = 'printing' | 'paused' | 'idle' | 'offline' | 'unconnected';

/** What a printer card shows: no connection, offline, or what the printer is doing. */
export function cardMode(l: PrinterLive | null): CardMode {
	if (!l) return 'unconnected';
	if (l.state !== 'online') return 'offline';
	const a = activity(l);
	return a.paused ? 'paused' : a.printing ? 'printing' : 'idle';
}
