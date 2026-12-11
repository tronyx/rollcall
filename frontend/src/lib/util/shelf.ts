import type { Printer, PrinterConnection } from '#lib/api/types.ts';
import { slotLabel, slotTrays } from '#lib/util/printerSlots.ts';

/** A printer slot a spool can go in, and what a person calls it. */
export interface SlotChoice {
	slot: number;
	label: string;
}

/**
 * The slots of a printer a spool can be put in: the ones a connected
 * printer reports (its AMS trays and external spool), else as many as its
 * filament slots are set to (an AMS's 4), else one for each of its tools.
 */
export function slotChoices(
	printer: Pick<Printer, 'extra_nozzles'> & Partial<Pick<Printer, 'filament_slots'>>,
	connection: Pick<PrinterConnection, 'kind' | 'live' | 'slots'> | null
): SlotChoice[] {
	const trays = connection ? slotTrays(connection) : [];
	if (trays.length > 0) return trays.map((t) => ({ slot: t.slot, label: t.label }));
	const tools = 1 + (printer.extra_nozzles?.length ?? 0);
	if (connection) {
		return Array.from({ length: tools }, (_, i) => ({
			slot: i,
			label: slotLabel(connection.kind, i)
		}));
	}
	const slots = printer.filament_slots ?? 0;
	if (slots > 1) {
		return Array.from({ length: slots }, (_, i) => ({ slot: i, label: `Slot ${i + 1}` }));
	}
	return Array.from({ length: tools }, (_, i) => ({
		slot: i,
		label: tools === 1 ? 'The printer' : `Tool T${i}`
	}));
}

/** A slot's name on a spool: "AMS 1 · slot 3" for a Bambu Lab printer. */
export function slotName(slot: number, connection: Pick<PrinterConnection, 'kind'> | null): string {
	if (connection) return slotLabel(connection.kind, slot);
	return `slot ${slot + 1}`;
}
