import type {
	ConnectionKind,
	Heater,
	Printer,
	PrinterLive,
	PrinterTelemetry,
	Tray
} from '#lib/api/types.ts';
import { dateTime } from '#lib/util/format.ts';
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
			label: `Filament · ${trayName(tray, l.trays.indexOf(tray))}`,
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

export const kindLabels: Record<ConnectionKind, string> = {
	bambu: 'Bambu Lab',
	moonraker: 'Moonraker',
	octoprint: 'OctoPrint',
	prusalink: 'PrusaLink'
};

/** The model and connection kind, without the kind when the model already says it ("Bambu Lab H3C"). */
export function modelLine(p: Pick<Printer, 'model'>, kind: ConnectionKind | null): string {
	return [
		p.model,
		kind && !p.model?.toLowerCase().startsWith(kindLabels[kind].toLowerCase()) && kindLabels[kind]
	]
		.filter(Boolean)
		.join(' · ');
}

export type StatusPill = { text: string; tone: string; dot: string };

/** The status pill: connected, offline, connecting or not connected; its dot is sky while printing. */
export function statusPill(l: PrinterLive | null): StatusPill {
	// A connection that is turned off is no connection at all.
	if (l?.state === 'off') {
		return {
			text: 'not connected',
			tone: 'text-slate-600 ring-1 ring-line-strong dark:text-slate-300',
			dot: 'bg-slate-400 dark:bg-slate-500'
		};
	}
	const text =
		l?.state === 'online'
			? 'connected'
			: l?.state === 'offline'
				? 'offline'
				: l
					? 'connecting'
					: 'not connected';
	const tone =
		l?.state === 'online'
			? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200'
			: l
				? 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-200'
				: 'text-slate-600 ring-1 ring-line-strong dark:text-slate-300';
	const dot =
		cardMode(l) === 'printing'
			? 'bg-sky-500 dark:bg-sky-400'
			: l?.state === 'online'
				? 'bg-emerald-500 dark:bg-emerald-400'
				: l?.state === 'offline'
					? 'bg-red-500 dark:bg-red-400'
					: l
						? 'bg-amber-500 dark:bg-amber-400'
						: 'bg-slate-400 dark:bg-slate-500';
	return { text, tone, dot };
}

/** A slot with nothing in it. */
export function isEmptyTray(t: Tray): boolean {
	return !t.color_hex && !t.filament_type;
}

/** A slot's name as the printer gives it, like "AMS 2 · slot 1", or its place in the row. */
export function trayName(t: Tray, i: number): string {
	return t.label || `Slot ${i + 1}`;
}

/** What a screen reader says for a slot: "AMS 2 · slot 1, PLA, 97% left". */
export function trayLabel(t: Tray, i: number): string {
	const name = trayName(t, i);
	if (isEmptyTray(t)) return `${name}, empty`;
	const parts = [name, t.filament_type ?? t.name ?? 'Filament'];
	if (t.remain_pct != null) parts.push(`${t.remain_pct}% left`);
	return parts.join(', ');
}

/** When the printer was last heard from: "seen just now", "seen 3 min ago", "seen 2 h ago". */
export function seenAgo(iso: string | null, now: Date): string | null {
	if (!iso) return null;
	const min = Math.floor((now.getTime() - new Date(iso).getTime()) / 60_000);
	if (min < 1) return 'seen just now';
	if (min < 60) return `seen ${min} min ago`;
	if (min < 24 * 60) return `seen ${Math.floor(min / 60)} h ago`;
	return `seen ${dateTime(iso)}`;
}

/** A printer's nozzle sizes, tool 0's first: "0.4" or "0.4 + 0.6". */
export function nozzleSizes(p: Pick<Printer, 'nozzle_diameter_mm' | 'extra_nozzles'>): string {
	return [p.nozzle_diameter_mm, ...(p.extra_nozzles ?? []).map((n) => n.diameter_mm)].join(' + ');
}
