// A customer's default addresses: the one marked, or else their first
// (oldest), as the server has it.

type Marked = { id: string; ships_default: boolean; bills_default: boolean };

/** Where their orders ship unless another address is picked. */
export function shipsTo<A extends Marked>(c: { addresses: A[] } | null | undefined): A | null {
	return c?.addresses.find((a) => a.ships_default) ?? c?.addresses[0] ?? null;
}

/** What their invoices are addressed to unless another address is picked. */
export function billsTo<A extends Marked>(c: { addresses: A[] } | null | undefined): A | null {
	return c?.addresses.find((a) => a.bills_default) ?? c?.addresses[0] ?? null;
}
