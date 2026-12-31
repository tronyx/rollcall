import type {
	AmsUnit,
	ConnectionKind,
	PrinterConnection,
	PrinterLive,
	PrintSlot,
	Tray
} from '#lib/api/types.ts';

/** The kinds of printer Rollcall connects to, as the connection form names them. */
export const CONNECTION_KINDS: { kind: ConnectionKind; label: string }[] = [
	{ kind: 'bambu', label: 'Bambu Lab' },
	{ kind: 'moonraker', label: 'Klipper (Moonraker), Snapmaker U1' },
	{ kind: 'prusalink', label: 'Prusa (PrusaLink)' },
	{ kind: 'octoprint', label: 'OctoPrint' }
];

/**
 * The AMS unit a Bambu Lab slot is in and its place there, both from 0:
 * slot `unit * 4 + position` for the AMS units, the unit's own number (128
 * and up) for an AMS HT. Null for an external spool.
 */
export function amsUnitOf(slot: number): { unit: number; position: number } | null {
	if (slot < 0 || slot >= 254) return null;
	if (slot >= 128) return { unit: slot, position: 0 };
	return { unit: Math.floor(slot / 4), position: slot % 4 };
}

/** What a person calls an AMS unit: "AMS 2", "AMS HT 1". */
export function amsUnitLabel(unit: number): string {
	return unit >= 128 ? `AMS HT ${unit - 127}` : `AMS ${unit + 1}`;
}

/** A slot's name when the printer doesn't report it now. */
export function slotLabel(kind: PrinterConnection['kind'], slot: number): string {
	if (kind !== 'bambu') return `Tool T${slot}`;
	const at = amsUnitOf(slot);
	if (!at) return slot === 254 ? 'External spool' : `External spool ${slot - 253}`;
	return at.unit >= 128
		? amsUnitLabel(at.unit)
		: `${amsUnitLabel(at.unit)} · slot ${at.position + 1}`;
}

/** The air in an AMS unit, in a few words: "38% humidity (level 2 of 5), 25 °C". */
export function amsAir(a: AmsUnit): string {
	const parts: string[] = [];
	if (a.humidity_pct != null) {
		parts.push(
			`${a.humidity_pct}% humidity${a.humidity_level != null ? ` (level ${a.humidity_level} of 5)` : ''}`
		);
	} else if (a.humidity_level != null) {
		parts.push(`humidity level ${a.humidity_level} of 5`);
	}
	if (a.temperature_c != null) parts.push(`${Math.round(a.temperature_c * 10) / 10} °C`);
	return parts.join(', ');
}

/**
 * Where a printer's estimate of a slot's grams comes from, for the hint
 * under the grams field. Null when there's no estimate to show.
 */
export function estimateNote(
	s: Pick<PrintSlot, 'grams'> & Partial<Pick<PrintSlot, 'estimated_grams' | 'printer_slot_label'>>
): string | null {
	if (s.grams != null || s.estimated_grams == null || s.estimated_grams <= 0) return null;
	const about = `About ${Math.round(s.estimated_grams * 10) / 10} g`;
	return s.printer_slot_label?.startsWith('AMS')
		? `${about}, estimated from how much the AMS says the spool lost. It counts in whole percent of a spool, so check it before you take it.`
		: `${about}, worked out from the printer's own numbers. Check it before you take it.`;
}

/** The printer's slots: the ones it reports, and any with a spool it doesn't report now. */
export function slotTrays(connection: Pick<PrinterConnection, 'kind' | 'live' | 'slots'>): Tray[] {
	const out = [...connection.live.trays];
	for (const s of connection.slots) {
		if (!out.some((t) => t.slot === s.slot)) {
			out.push({
				slot: s.slot,
				label: slotLabel(connection.kind, s.slot),
				filament_type: null,
				color_hex: null,
				name: null,
				tag: null,
				unit: null,
				position: null,
				remain_pct: null,
				...(connection.kind === 'bambu' ? (amsUnitOf(s.slot) ?? {}) : {})
			});
		}
	}
	return out.sort((a, b) => a.slot - b.slot);
}

/** What the printer is doing: printing (or paused on) a job, or idle. */
export function activity(l: PrinterLive): { printing: boolean; paused: boolean; text: string } {
	// The server says whether a print is under way, for every kind of printer.
	const busy = l.busy;
	const paused = busy && l.paused;
	const progress = l.progress != null ? `, ${l.progress}%` : '';
	const doing = l.job
		? `${paused ? 'Paused on' : 'Printing'} ${l.job}${progress}`
		: `${paused ? 'Paused' : 'Printing'}${progress}`;
	return {
		printing: busy,
		paused,
		text: busy
			? doing
			: // OctoPrint runs, but has no connection to its printer.
				l.print_state?.toUpperCase().startsWith('OFFLINE')
				? 'OctoPrint has no printer'
				: 'Idle'
	};
}
