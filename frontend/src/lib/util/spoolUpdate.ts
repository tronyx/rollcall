import type { Spool, UpdateSpool } from '#lib/api/types.ts';

/**
 * The full update body for a spool as it is, with a few fields changed:
 * for quick edits (status, location, empty spool weight) without the form.
 */
export function spoolUpdate(s: Spool, changes: Partial<UpdateSpool>): UpdateSpool {
	return {
		filament_id: s.filament_id,
		label_code: s.label_code,
		location_id: s.location_id,
		status: s.status,
		initial_weight_g: s.initial_weight_g,
		spool_count: s.spool_count,
		tare_weight_g: s.tare_weight_g,
		is_refill: s.is_refill,
		purchase_price: s.purchase_price,
		currency: s.currency,
		purchase_date: s.purchase_date,
		vendor: s.vendor,
		acquisition: s.acquisition,
		discounted: s.discounted,
		discount_note: s.discount_note,
		lot_number: s.lot_number,
		last_dried_at: s.last_dried_at,
		notes: s.notes,
		...changes
	};
}
