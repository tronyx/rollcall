// Things to test with: a spool and a reorder line with every field filled
// in, so a test names only what it is about.
import type { Reorder, Spool, User } from '#lib/api/types.ts';

let made = 0;

/** A started spool of black PLA with 600 g of 1 kg left, changed by `over`. */
export function makeSpool(over: Partial<Spool> = {}): Spool {
	made += 1;
	return {
		id: `spool-${made}`,
		label_code: `R-${String(made).padStart(4, '0')}`,
		status: 'active',
		initial_weight_g: 1000,
		remaining_weight_g: 600,
		tare_weight_g: null,
		is_refill: false,
		favorite: false,
		spool_count: 1,
		spool_weight_g: 1000,
		spools_left: 1,
		remaining_pct: 60,
		is_low_stock: false,
		purchase_price: null,
		currency: 'EUR',
		purchase_date: null,
		vendor: null,
		acquisition: 'purchase',
		discounted: false,
		discount_note: null,
		lot_number: null,
		printer_tag: null,
		tag_uids: [],
		opened_at: '2026-01-01T00:00:00Z',
		last_dried_at: null,
		emptied_at: null,
		last_checked_at: null,
		notes: null,
		created_at: '2026-01-01T00:00:00Z',
		updated_at: '2026-01-01T00:00:00Z',
		filament_id: `filament-${made}`,
		product_name: null,
		color_name: 'Black',
		color_hex: '#111111',
		color_hex_secondary: null,
		color_hexes: ['#111111'],
		multi_color: null,
		finish: null,
		td_value: null,
		diameter_mm: 1.75,
		image_url: null,
		brand_id: 'brand-1',
		brand_name: 'Prusament',
		material_id: 'material-1',
		material_code: 'PLA',
		location_id: null,
		location_name: null,
		in_printers: [],
		location_kind: null,
		access: 'owner',
		owner_username: null,
		custom: [],
		is_abrasive: false,
		dry_by: null,
		needs_drying: false,
		remaining_length_m: null,
		...over
	} as Spool;
}

/** A filament on the reorder list because fewer spools are left than kept. */
export function makeReorder(over: Partial<Reorder> = {}): Reorder {
	made += 1;
	return {
		filament_id: `filament-${made}`,
		name: 'Prusament PLA Black',
		color_hex: '#111111',
		spools_left: 1,
		reorder_below: 2,
		spool_id: `spool-${made}`,
		reasons: ['count'],
		reason: '1 of 2 spools left',
		grams_left: 600,
		promised_g: 0,
		grams_per_day: null,
		days_left: null,
		...over
	};
}

/** An account that may change things, or a view-only one. */
export function makeUser(role: User['role'] = 'member'): User {
	return {
		id: 'user-1',
		username: 'sam',
		role,
		is_admin: role === 'admin',
		created_at: '2026-01-01T00:00:00Z'
	};
}
