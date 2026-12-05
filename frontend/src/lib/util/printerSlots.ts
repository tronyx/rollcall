import type { PrinterConnection, PrinterLive, Tray } from '#lib/api/types.ts';

/** A slot's name when the printer doesn't report it now. */
export function slotLabel(kind: PrinterConnection['kind'], slot: number): string {
	if (kind !== 'bambu') return `Tool T${slot}`;
	if (slot < 128) return `AMS ${Math.floor(slot / 4) + 1} slot ${(slot % 4) + 1}`;
	if (slot < 254) return `AMS HT ${slot - 127}`;
	return 'External spool';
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
				tag: null
			});
		}
	}
	return out.sort((a, b) => a.slot - b.slot);
}

/** What the printer is doing: printing (or paused on) a job, or idle. */
export function activity(l: PrinterLive): { printing: boolean; paused: boolean; text: string } {
	// Bambu says RUNNING and PAUSE, Klipper printing and paused.
	const s = l.print_state?.toUpperCase();
	const paused = s === 'PAUSE' || s === 'PAUSED';
	const busy = !!s && (paused || ['PREPARE', 'RUNNING', 'PRINTING'].includes(s)) && !!l.job;
	return {
		printing: busy,
		paused: busy && paused,
		text: busy
			? `${paused ? 'Paused on' : 'Printing'} ${l.job}${l.progress != null ? `, ${l.progress}%` : ''}`
			: 'Idle'
	};
}
