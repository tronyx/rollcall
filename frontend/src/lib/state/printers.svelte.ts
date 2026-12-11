import { api } from '#lib/api/client.ts';
import type { Printer, PrinterConnection } from '#lib/api/types.ts';

/**
 * Your printers and their connections, loaded once for every spool card on
 * a page (each offers "Load into printer") instead of by each of them.
 */
export const printerList = $state<{
	printers: Printer[];
	connections: PrinterConnection[];
	ready: boolean;
}>({ printers: [], connections: [], ready: false });

let loading: Promise<void> | null = null;

/** Loads them the first time; `again` reads them afresh (after loading a spool). */
export function loadPrinters(again = false): Promise<void> {
	if (loading && !again) return loading;
	loading = (async () => {
		try {
			const [printers, connections] = await Promise.all([
				api.printers(),
				api.printerConnections().catch(() => [] as PrinterConnection[])
			]);
			printerList.printers = printers;
			printerList.connections = connections;
		} catch {
			// Without them there's nothing to load a spool into; the cards
			// keep their usual buttons.
		} finally {
			printerList.ready = true;
		}
	})();
	return loading;
}

/** The printer's connection, if it has one. */
export function connectionOf(printerId: string): PrinterConnection | null {
	return printerList.connections.find((c) => c.printer_id === printerId) ?? null;
}
