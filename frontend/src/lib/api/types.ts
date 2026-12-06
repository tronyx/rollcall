// Mirrors the Rust DTOs in backend/src/models and backend/src/scraper.

export type SpoolStatus = 'sealed' | 'active' | 'drying' | 'empty' | 'archived';
export type WeightEventKind = 'initial' | 'print' | 'quick_adjust' | 'weigh_in' | 'correction';
export type LocationKind = 'dry_box' | 'ams_slot' | 'printer' | 'dryer' | 'shelf' | 'other';
export type SpecSource = 'manual' | 'scraped' | 'llm';
export type AcquisitionKind = 'bought' | 'gift' | 'other';
/** How a filament looks printed, which the swatch draws. */
export type Finish =
	'matte' | 'glossy' | 'silk' | 'translucent' | 'sparkle' | 'glow' | 'marble' | 'wood' | 'carbon';
/** How a filament of several colors carries them: side by side in the strand, or one after another along it. */
export type MultiColor = 'coextruded' | 'gradient';

export interface Spool {
	id: string;
	label_code: string | null;
	status: SpoolStatus;
	initial_weight_g: number;
	remaining_weight_g: number;
	tare_weight_g: number | null;
	/** Filament without a spool of its own. */
	is_refill: boolean;
	/** Starred, to find it quickly. */
	favorite: boolean;
	/** How many spools this entry tracks; the weights are totals across them. */
	spool_count: number;
	/** One spool's net weight. */
	spool_weight_g: number;
	/** Spools not used up yet, counting a started one. */
	spools_left: number;
	remaining_pct: number;
	is_low_stock: boolean;
	purchase_price: number | null;
	currency: string;
	purchase_date: string | null;
	vendor: string | null;
	acquisition: AcquisitionKind;
	discounted: boolean;
	discount_note: string | null;
	lot_number: string | null;
	/** The RFID tag a printer reads on the spool (a Bambu Lab tray UUID). */
	printer_tag: string | null;
	opened_at: string | null;
	last_dried_at: string | null;
	emptied_at: string | null;
	notes: string | null;
	created_at: string;
	updated_at: string;
	filament_id: string;
	product_name: string | null;
	color_name: string;
	/** The first color, or the only one. */
	color_hex: string | null;
	color_hex_secondary: string | null;
	/** Every color of the filament in order, the two above included. */
	color_hexes: string[];
	/** Null when unknown, or with one color. */
	multi_color: MultiColor | null;
	/** Null when unknown. */
	finish: Finish | null;
	/** HueForge transmission distance (mm), which says how see-through it is. */
	td_value: number | null;
	diameter_mm: number;
	image_url: string | null;
	brand_id: string;
	brand_name: string;
	material_id: string;
	material_code: string;
	location_id: string | null;
	location_name: string | null;
	location_kind: LocationKind | null;
	/** What you may do with it: your own, or shared with you in a location. */
	access: Access;
	/** The owner's username, when the spool isn't yours. */
	owner_username: string | null;
	/** The owner's custom fields, each with this spool's value or null. */
	custom: CustomValue[];
	/** Abrasive filament (the filament's flag, else its material's): needs a hardened nozzle. */
	is_abrasive: boolean;
	/** When an open spool is due for drying; null for sealed spools or materials without a reminder. */
	dry_by: string | null;
	needs_drying: boolean;
	/** Metres left, from the density and diameter. */
	remaining_length_m: number | null;
}

export type FieldKind = 'text' | 'number' | 'boolean' | 'choice' | 'date';

/** A field you add to your spools. */
export interface CustomField {
	id: string;
	name: string;
	kind: FieldKind;
	/** For kind `choice`. */
	choices: string[];
	sort_order: number;
}

export interface SaveCustomField {
	name: string;
	/** Only when creating; a field's kind can't change. */
	kind?: FieldKind;
	choices?: string[];
	sort_order?: number;
}

export interface CustomValue {
	field_id: string;
	name: string;
	kind: FieldKind;
	choices: string[];
	value: string | null;
}

export interface SpoolFilter {
	q?: string;
	material?: string;
	material_family?: string;
	brand_id?: string;
	location_id?: string;
	status?: SpoolStatus;
	color?: string;
	low_stock?: boolean;
	include_empty?: boolean;
	/** Only starred spools. */
	favorite?: boolean;
	/** Only filaments with this finish. */
	finish?: Finish;
	/** Custom field filters, by field id. */
	fields?: Record<string, string>;
	/** Only spools of this filament. */
	filament_id?: string;
}

/**
 * What `GET /api/spools` takes besides the filters, for a list the server
 * sorts and gives in pages.
 */
export interface SpoolQuery extends SpoolFilter {
	/** How many to return, at most 5000. Left out: all of them. */
	limit?: number;
	/** The `X-Next-Cursor` of the page before. */
	cursor?: string;
	sort?: 'default' | 'remaining' | 'recent' | 'color';
	/** Only spools whose color is in this family, such as `red` or `grey`. */
	hue?: string;
	/** Only open spools that are due for drying. */
	needs_drying?: boolean;
	/** Only yours, or only the ones shared with you. */
	owner?: 'mine' | 'shared';
}

/** `GET /api/spools/summary`: counts over every spool the filters match. */
export interface SpoolSummary {
	/** Spools the list would show, with `hue`, `needs_drying` and `owner` applied. */
	total: number;
	/** Before those three narrow it, as the counts below are. */
	mine: number;
	shared: number;
	needs_drying: number;
	/** The color families that have a spool. */
	hues: string[];
}

export interface FilamentSpecs {
	nozzle_temp_min_c: number | null;
	nozzle_temp_max_c: number | null;
	bed_temp_min_c: number | null;
	bed_temp_max_c: number | null;
	print_speed_min_mm_s: number | null;
	print_speed_max_mm_s: number | null;
	drying_temp_c: number | null;
	drying_time_min: number | null;
	density_g_cm3?: number | null;
	td_value?: number | null;
}

/** How a filament looks, as sent when adding or changing one. */
export interface FilamentLook {
	/**
	 * Every color in order, up to eight. When sent it wins over `color_hex`
	 * and `color_hex_secondary`, which become its first two.
	 */
	color_hexes?: string[];
	/** Left out: guessed from the names (new) or kept (changed). Null: unknown. */
	multi_color?: MultiColor | null;
	/** Left out: guessed from the names (new) or kept (changed). Null: unknown. */
	finish?: Finish | null;
}

/**
 * A filament defined inline when adding a spool. The brand and the material
 * (by its code, like `PETG` or `PCTG`) are added if they're new.
 */
export interface NewFilament extends FilamentSpecs, FilamentLook {
	brand_name: string;
	material_code: string;
	product_name: string | null;
	color_name: string;
	/** The first color, for clients that send one or two. `color_hexes` wins. */
	color_hex?: string | null;
	color_hex_secondary?: string | null;
	diameter_mm: number;
	nominal_weight_g: number | null;
	typical_tare_g?: number | null;
	source_url: string | null;
	image_url: string | null;
	spec_source: SpecSource;
	scrape_raw?: unknown;
	/** Null or left out: as its material is. */
	is_abrasive?: boolean | null;
}

/** A filament product, as `GET /api/filaments/{id}` returns it. */
export interface Filament extends FilamentSpecs {
	id: string;
	brand_id: string;
	brand_name: string;
	material_id: string;
	material_code: string;
	product_name: string | null;
	color_name: string;
	/** The first color, or the only one. */
	color_hex: string | null;
	color_hex_secondary: string | null;
	/** Every color in order, the two above included. */
	color_hexes: string[];
	/** Null when unknown, or with one color. */
	multi_color: MultiColor | null;
	/** Null when unknown. */
	finish: Finish | null;
	diameter_mm: number;
	nominal_weight_g: number | null;
	typical_tare_g: number | null;
	source_url: string | null;
	image_url: string | null;
	/** Null: as its material is. */
	is_abrasive: boolean | null;
	/** Keep at least this many spools; below it, it's time to reorder. */
	reorder_below: number | null;
	spec_source: SpecSource;
	scraped_at: string | null;
	created_at: string;
	updated_at: string;
}

/**
 * `PUT /api/filaments/{id}`: replaces every field, so send them all. (The
 * colors after the second, the finish and the color kind are kept when left
 * out, for clients from before they existed.)
 */
export interface UpdateFilament extends FilamentSpecs, FilamentLook {
	brand_name: string;
	material_code: string;
	product_name: string | null;
	color_name: string;
	/** The first two colors, unless `color_hexes` is sent. */
	color_hex?: string | null;
	color_hex_secondary?: string | null;
	diameter_mm: number;
	nominal_weight_g: number | null;
	typical_tare_g: number | null;
	source_url: string | null;
	image_url: string | null;
	/** Null: as its material is. */
	is_abrasive?: boolean | null;
}

/** `PUT /api/spools/{id}`: replaces the editable fields. Remaining weight
 * only changes through the weight endpoint, so every change is logged. */
export interface UpdateSpool {
	filament_id: string;
	label_code: string | null;
	location_id: string | null;
	status: SpoolStatus;
	/** Total across all `spool_count` spools. */
	initial_weight_g: number;
	tare_weight_g: number | null;
	is_refill: boolean;
	/** Changing it adds or takes off whole spools of filament. */
	spool_count?: number;
	purchase_price: number | null;
	currency: string;
	purchase_date: string | null;
	vendor: string | null;
	acquisition: AcquisitionKind;
	discounted: boolean;
	discount_note: string | null;
	lot_number: string | null;
	last_dried_at: string | null;
	notes: string | null;
}

export interface CreateSpool {
	filament_id?: string;
	filament?: NewFilament;
	label_code?: string | null;
	location_id?: string | null;
	status?: SpoolStatus;
	initial_weight_g: number;
	remaining_weight_g?: number | null;
	tare_weight_g?: number | null;
	is_refill?: boolean;
	/** How many spools (1 to 999); `initial_weight_g` is the total across them. */
	spool_count?: number;
	purchase_price?: number | null;
	currency?: string | null;
	purchase_date?: string | null;
	vendor?: string | null;
	acquisition?: AcquisitionKind;
	discounted?: boolean;
	discount_note?: string | null;
	lot_number?: string | null;
	notes?: string | null;
}

export interface WeightAdjustment {
	kind: Exclude<WeightEventKind, 'initial'>;
	delta_g?: number;
	gross_reading_g?: number;
	print_name?: string;
	note?: string;
	/** For a correction that undoes an event: its id. Undoing a print's event puts the print back too. */
	undoes?: number;
	/**
	 * `false`: refuse (409 `would_empty`, with `remaining_g`) a deduction of
	 * more than is left, or a weigh-in at or under the empty spool's weight.
	 * `true`: the person was asked and meant it.
	 */
	allow_empty?: boolean;
}

/** `POST /api/prints/by-hand`: a print of one filament or several, without a slicer's file. */
export interface ByHandPrint {
	name?: string;
	filaments: { spool_id: string; grams: number }[];
	/** As for a weight change; a refusal names the `spool_id` it is about. */
	allow_empty?: boolean;
}

/** `POST /api/spools/{id}/move`. */
export interface MoveSpool {
	location_id: string | null;
	/** What the spools already there do: stay, go where this one came from, or go to `occupants_to`. */
	occupants?: 'leave' | 'swap' | 'move';
	occupants_to?: string | null;
}

/** What a move did: the spool, and the ones that made room for it. */
export interface MovedSpools {
	spool: Spool;
	moved_out: Spool[];
}

export interface WeightEvent {
	id: number;
	spool_id: string;
	kind: WeightEventKind;
	delta_g: number;
	weight_after_g: number;
	gross_reading_g: number | null;
	print_name: string | null;
	note: string | null;
	created_at: string;
}

export interface WeightChange {
	spool: Spool;
	event: WeightEvent;
}

export interface InventoryStats {
	spools_in_stock: number;
	spools_sealed: number;
	spools_active: number;
	spools_drying: number;
	spools_empty: number;
	remaining_kg: number;
	low_stock_count: number;
	low_stock_threshold_g: number;
	/** Of `spools_in_stock`, the ones that are someone else's, shared with you. */
	shared_spools_in_stock: number;
	/** Of `remaining_kg`, what is on those. */
	shared_remaining_kg: number;
}

export interface Brand {
	id: string;
	name: string;
	website: string | null;
}

/** A reusable spool a refill goes on, and what it weighs empty. */
export interface ReusableSpool {
	id: string;
	name: string;
	weight_g: number;
}

export type NewReusableSpool = Omit<ReusableSpool, 'id'>;

/** A regular spool's empty weight, from the built-in spoolz list. */
export interface KnownSpool {
	name: string;
	weight_g: number;
}

export interface Material {
	id: string;
	code: string;
	display_name: string;
	family: string;
	is_abrasive: boolean;
	density_g_cm3: number | null;
	default_drying_temp_c: number | null;
	default_drying_time_min: number | null;
	default_nozzle_temp_min_c: number | null;
	default_nozzle_temp_max_c: number | null;
	default_bed_temp_min_c: number | null;
	default_bed_temp_max_c: number | null;
	/** Days an opened spool stays dry enough; null: no drying reminder. */
	dry_after_days: number | null;
	/** How many filaments, of every account, are of it. One in use can't be removed. */
	filament_count: number;
}

/** `PUT /api/materials/{id}` (admins). The code and family change only when sent. */
export type MaterialDefaults = Omit<Material, 'id' | 'code' | 'family' | 'filament_count'> & {
	code?: string;
	family?: string;
};

/**
 * `POST /api/materials` (admins). What is left out comes from the code: its
 * family, whether it's abrasive, and the defaults of its family's material.
 */
export type NewMaterial = { code: string; display_name?: string; family?: string } & Partial<
	Omit<Material, 'id' | 'code' | 'family' | 'display_name' | 'filament_count'>
>;

export type Access = 'owner' | 'edit' | 'view';
export type ShareAccess = 'view' | 'edit';

export interface Location {
	id: string;
	name: string;
	kind: LocationKind;
	description: string | null;
	sort_order: number;
	/** `owner` for yours, else what its owner shared with you. */
	access: Access;
	/** The owner's username, for a location shared with you. */
	owner_username: string | null;
	/** How many accounts you shared it with (yours only). */
	share_count: number;
	/** The location this one sits in. */
	parent_id: string | null;
	/** How many spools fit, if you said. */
	capacity: number | null;
	/** Spools in it now (not counting the locations inside), each roll counted. */
	spools_here: number;
}

export interface LocationShare {
	user_id: string;
	username: string;
	access: ShareAccess;
}

export interface NewLocation {
	name: string;
	kind: LocationKind;
	description: string | null;
	sort_order: number;
	parent_id?: string | null;
	capacity?: number | null;
}

/** `POST /api/locations/batch`: `count` locations named "{name} {n}", from `start`. */
export interface NewLocations extends NewLocation {
	count: number;
	start?: number;
}

/** One entry in the activity feed. */
export interface Activity {
	id: string;
	action:
		| 'added'
		| 'changed'
		| 'moved'
		| 'weight'
		| 'deleted'
		| 'merged'
		| 'split'
		| 'printed'
		| 'unprinted';
	/** What it happened to, as it was named then. */
	subject: string;
	detail: string | null;
	created_at: string;
	/** Who did it; null for a printer, or an account that's gone. */
	actor_username: string | null;
	by_me: boolean;
	/** The inventory's owner, when it isn't yours. */
	owner_username: string | null;
	/** The spool, while it still exists. */
	spool_id: string | null;
	print_id: string | null;
}

export interface Printer {
	id: string;
	name: string;
	model: string | null;
	nozzle_diameter_mm: number;
	is_default: boolean;
	notes: string | null;
	/** Fit for abrasive filament. */
	hardened_nozzle: boolean;
	/** What it draws while printing, in watts. */
	power_w: number | null;
	/**
	 * The nozzles of the tools after the first, on a printer with more than
	 * one (IDEX, a tool changer). `nozzle_diameter_mm` is tool 0's.
	 */
	extra_nozzles: ToolNozzle[];
}

/** The nozzle on one of a printer's tools: T1 is tool 1. */
export interface ToolNozzle {
	tool: number;
	diameter_mm: number;
}

/** `extra_nozzles` left out stay as they are; a list replaces them. */
export type NewPrinter = Omit<Printer, 'id' | 'extra_nozzles'> & { extra_nozzles?: ToolNozzle[] };

/** How Rollcall reaches a printer. */
export type ConnectionKind = 'bambu' | 'moonraker' | 'prusalink' | 'octoprint';

export type LinkState = 'off' | 'connecting' | 'online' | 'offline';

/** One of the printer's filament slots, as the printer reports it. */
export interface Tray {
	/**
	 * The slot's number. On a Bambu Lab printer it is `unit * 4 + position`
	 * for the AMS units, 128 and up for an AMS HT, 254 and 255 for external
	 * spools; on the others it is the tool's index.
	 */
	slot: number;
	/** "AMS 1 · slot 2", "AMS HT 1", "External spool" or "Tool T1". */
	label: string;
	/** The AMS unit the slot is in, from 0, where the printer reports units. */
	unit?: number | null;
	/** The slot's place in its unit, from 0. */
	position?: number | null;
	/** Percent of the spool the AMS says is left, when it knows. */
	remain_pct?: number | null;
	filament_type: string | null;
	color_hex: string | null;
	name: string | null;
	/** The RFID tag the printer read on the spool, when there is one. */
	tag: string | null;
}

/** What a connected printer is doing, as last heard. */
export interface PrinterLive {
	state: LinkState;
	/** Why it's offline, or a problem logging a print. */
	message: string | null;
	print_state: string | null;
	job: string | null;
	progress: number | null;
	trays: Tray[];
	/** The printer's AMS units and the air in them, where it has them. */
	ams?: AmsUnit[];
	/** What the printer reports as wrong right now. */
	faults?: PrinterFault[];
	last_seen_at: string | null;
}

/** One AMS unit, as the printer reports it. */
export interface AmsUnit {
	/** From 0; 128 and up for an AMS HT. */
	unit: number;
	/** "AMS 1" or "AMS HT 1". */
	label: string;
	/** Relative humidity in percent, when the unit measures it. */
	humidity_pct: number | null;
	/** As Bambu Studio shows it: 1 (dry) to 5 (wet). */
	humidity_level: number | null;
	temperature_c: number | null;
}

/** Something the printer says is wrong with it. */
export interface PrinterFault {
	/** The printer's own code, like `HMS_0700_2000_0002_0001`. */
	code: string;
	text: string;
}

export interface PrinterSlot {
	slot: number;
	spool_id: string;
}

export interface PrinterConnection {
	printer_id: string;
	kind: ConnectionKind;
	host: string;
	serial: string | null;
	username: string | null;
	has_secret: boolean;
	enabled: boolean;
	live: PrinterLive;
	slots: PrinterSlot[];
}

export interface SaveConnection {
	kind: ConnectionKind;
	host: string;
	serial?: string | null;
	username?: string | null;
	/** Left out to keep the saved one. */
	secret?: string | null;
	enabled: boolean;
}

/** The values you can tune per printer. Empty ones fall back to the filament's. */
export interface TunedValues {
	nozzle_temp_c: number | null;
	first_layer_nozzle_temp_c: number | null;
	bed_temp_c: number | null;
	print_speed_mm_s: number | null;
	max_volumetric_speed_mm3_s: number | null;
	flow_ratio: number | null;
	pressure_advance: number | null;
	retraction_length_mm: number | null;
	retraction_speed_mm_s: number | null;
	fan_speed_pct: number | null;
	drying_temp_c: number | null;
	drying_time_min: number | null;
}

export interface TunedSettings extends TunedValues {
	id: string;
	filament_id: string;
	/** Null for the settings that apply to any printer. */
	printer_id: string | null;
	printer_name: string | null;
	/** The nozzle size these were dialed in with; null for any size. */
	nozzle_diameter_mm: number | null;
	notes: string | null;
	verified_at: string | null;
	updated_at: string;
}

export interface SaveTunedSettings extends TunedValues {
	printer_id: string | null;
	/** Null or left out for any nozzle size. */
	nozzle_diameter_mm?: number | null;
	notes: string | null;
	verified: boolean;
}

export interface AppSettings {
	low_stock_threshold_g: number;
	default_currency: string;
	/** What a kWh costs, in `default_currency`; null leaves power out of costs. */
	electricity_rate: number | null;
	/** A spool's humidity reading over this, in percent, is told through your notifications; null tells none. */
	humidity_alert_pct: number | null;
	/** The grams the two quick-deduct buttons take. Left out of an update, they stay. */
	quick_deduct_1_g?: number | null;
	quick_deduct_2_g?: number | null;
}

export type FieldSource =
	| 'shopify_json'
	| 'json_ld'
	| 'site_adapter'
	| 'spec_table'
	| 'meta_tags'
	| 'title'
	| 'page_text'
	| 'llm'
	| 'url'
	| 'derived';

export interface ParseDraft extends FilamentSpecs {
	title: string | null;
	brand_name: string | null;
	material_code: string | null;
	product_name: string | null;
	color_name: string | null;
	color_hex: string | null;
	image_url: string | null;
	diameter_mm: number | null;
	nominal_weight_g: number | null;
	price: number | null;
	currency: string | null;
	/** Guessed from the names; never among `missing`. */
	finish?: Finish | null;
}

export interface ParseResult {
	url: string;
	final_url: string | null;
	fetched: boolean;
	blocked: boolean;
	complete: boolean;
	draft: ParseDraft;
	sources: Partial<Record<keyof ParseDraft, FieldSource>>;
	missing: (keyof ParseDraft)[];
	warnings: string[];
}

/** A reading for a spool, or for a location and so the spools kept there. */
export interface HumidityReading {
	id: string;
	spool_id: string | null;
	location_id: string | null;
	/** The location's name, for a reading that belongs to one. */
	location_name: string | null;
	measured_at: string;
	humidity_pct: number;
	temperature_c: number | null;
	note: string | null;
}

export interface NewHumidityReading {
	measured_at?: string | null;
	humidity_pct: number;
	temperature_c?: number | null;
	note?: string | null;
}

export type EquipmentCategory = 'equipment' | 'accessory';

/** A piece of equipment (nozzle, AMS, dryer) or an accessory (build plate, tool). */
export interface Equipment {
	id: string;
	category: EquipmentCategory;
	kind: string | null;
	name: string;
	brand_id: string | null;
	brand_name: string | null;
	printer_id: string | null;
	printer_name: string | null;
	model: string | null;
	quantity: number;
	retired: boolean;
	acquisition: AcquisitionKind;
	acquired_on: string | null;
	acquired_from: string | null;
	price: number | null;
	currency: string;
	discounted: boolean;
	discount_note: string | null;
	notes: string | null;
	/** A nozzle's (or hotend's) diameter. */
	nozzle_diameter_mm: number | null;
	/** A build plate's surface, like "Textured PEI". */
	plate_surface: string | null;
	/** With a printer: on it now (true), or a spare or alternative for it (false). */
	installed: boolean;
	created_at: string;
	updated_at: string;
	/** The first photo, shown on the card. */
	photo_url: string | null;
}

export interface SaveEquipment {
	category: EquipmentCategory;
	kind: string | null;
	name: string;
	brand_name: string | null;
	printer_id: string | null;
	model: string | null;
	quantity: number;
	retired: boolean;
	acquisition: AcquisitionKind;
	acquired_on: string | null;
	acquired_from: string | null;
	price: number | null;
	currency: string | null;
	discounted: boolean;
	discount_note: string | null;
	notes: string | null;
	nozzle_diameter_mm?: number | null;
	plate_surface?: string | null;
	/** On the printer now, rather than a spare for it. Needs `printer_id`. */
	installed?: boolean;
}

export interface EquipmentFilter {
	category?: EquipmentCategory | '';
	brand_id?: string;
	/** A printer id, or "none" for items not tied to a printer. */
	printer?: string;
	q?: string;
	include_retired?: boolean;
}

/** Whose photo it is: exactly one of these. */
export type PhotoOwner = { spool_id: string } | { filament_id: string } | { equipment_id: string };

export interface Photo {
	id: string;
	spool_id: string | null;
	filament_id: string | null;
	equipment_id: string | null;
	content_type: string;
	size_bytes: number;
	original_name: string | null;
	caption: string | null;
	created_at: string;
	/** Where the image is served: `/api/photos/{id}/file`. */
	url: string;
}

export type PrintSlotStatus = 'pending' | 'logged' | 'skipped';

/** A print logged from OrcaSlicer or Bambu Studio. */
export interface Print {
	id: string;
	name: string;
	slicer: string | null;
	printer_preset: string | null;
	/** When it was logged or sliced. This never moves. */
	created_at: string;
	/** When the printer started it, when that is known. */
	started_at: string | null;
	/** When it finished or was marked printed; null while it waits to be printed. */
	finished_at: string | null;
	/**
	 * Sliced but not printed yet: it takes no filament until a connected
	 * printer reports it or it's marked printed, and goes after 7 days.
	 */
	awaiting_print: boolean;
	/** The connected printer that reported it; null for a slicer upload. */
	printer_id: string | null;
	printer_name: string | null;
	/** The project it was for, if any. */
	project_id: string | null;
	project_name: string | null;
	/** The model from the library it printed, if any. */
	model_id: string | null;
	model_name: string | null;
	/** A failed print still used its filament. */
	outcome: PrintOutcome;
	/** How long it ran (or the slicer's estimate), in seconds. */
	duration_s: number | null;
	/** What that time cost in electricity, in `power_currency`. */
	power_cost: number | null;
	power_currency: string | null;
	/** The energy it took, in Wh, at the watts its printer drew when it was logged. */
	power_wh: number | null;
	slots: PrintSlot[];
}

export type PrintOutcome = 'success' | 'failed';

/** Amounts by currency code, e.g. `{ USD: 12.5 }`. */
export type Costs = Record<string, number>;

/** A group of prints, to see what one thing took and cost. */
export interface Project {
	id: string;
	name: string;
	notes: string | null;
	archived: boolean;
	created_at: string;
	print_count: number;
	failed_count: number;
	/** Filament taken from spools for its prints. */
	grams: number;
	costs: Costs;
	/** Hours its prints ran, of those with a known time. */
	hours: number;
	power_cost: number | null;
	power_currency: string | null;
}

/** Filament a project is planned to need, against what's in stock. */
export interface PlannedFilament {
	filament_id: string;
	grams: number;
	brand_name: string;
	material_code: string;
	product_name: string | null;
	color_name: string;
	color_hex: string | null;
	/** Taken by the project's prints so far. */
	used_g: number;
	/** Left on your spools of it. */
	in_stock_g: number;
	/** How much more you need than you have; 0 when you have enough. */
	short_g: number;
}

export interface NewProject {
	name: string;
	notes?: string | null;
	archived?: boolean;
}

/** What your prints took from your spools, over some months. */
export interface UsageStats {
	totals: {
		prints: number;
		failed_prints: number;
		grams: number;
		failed_grams: number;
		costs: Costs;
		failed_costs: Costs;
		/** Prints still waiting for a spool: not counted until one is picked. */
		pending_prints: number;
		/** Hours printed, of the prints with a known time. */
		hours: number;
		/** Electricity for those hours, in `power_currency`. */
		power_cost: number | null;
		power_currency: string | null;
		/**
		 * Grams that left spools other than by a logged print: weigh-ins, quick
		 * deducts, "set remaining" and scale readings, less what prints took.
		 */
		other_grams: number;
		other_costs: Costs;
	};
	/** Oldest first; "2026-11". */
	months: {
		month: string;
		prints: number;
		grams: number;
		failed_grams: number;
		costs: Costs;
		other_grams: number;
		other_costs: Costs;
	}[];
	by_material: UsageGroup[];
	by_brand: UsageGroup[];
	by_printer: UsageGroup[];
	top_projects: UsageGroup[];
}

export interface UsageGroup {
	id: string | null;
	name: string;
	prints: number;
	grams: number;
	costs: Costs;
	/** Used other than by a logged print; always 0 for printers and projects. */
	other_grams: number;
	other_costs: Costs;
}

/** One filament a print used, and the spool it came from. */
export interface PrintSlot {
	/** 1-based, as the slicer numbers its filaments. */
	slot: number;
	/** Null for a print a printer reported whose file it doesn't share, until entered. */
	grams: number | null;
	/** The slicer's filament preset. */
	profile_name: string | null;
	filament_type: string | null;
	color_hex: string | null;
	status: PrintSlotStatus;
	spool_id: string | null;
	weight_event_id: number | null;
	/** The printer's slot it came from, for a print a printer reported without grams. */
	printer_slot?: number | null;
	/** What a person calls that slot, like "AMS 2 · slot 3". */
	printer_slot_label?: string | null;
	/**
	 * The grams the printer's own count suggests while `grams` isn't known
	 * (the percent an AMS says the spool lost). To show and confirm.
	 */
	estimated_grams?: number | null;
	/** The Rollcall filament this preset is known to be. */
	profile_filament_id: string | null;
	/** The filament it was taken from, while that filament exists. */
	filament_id: string | null;
	/**
	 * What the filament was when it was taken, kept as it was then: it stays
	 * after the spool is deleted or the filament renamed.
	 */
	used: {
		brand_name: string;
		material_code: string;
		color_name: string;
		color_hex: string | null;
	} | null;
	/** What the slot's grams cost when they were taken, in `currency`; null without a price. */
	cost: number | null;
	currency: string | null;
	/** The spool as it is now; null once it is deleted. */
	spool: {
		label_code: string | null;
		brand_name: string;
		material_code: string;
		product_name: string | null;
		color_name: string;
		color_hex: string | null;
		remaining_weight_g: number;
		/** What this slot's grams cost, from the spool's price; null without one. */
		cost: number | null;
		currency: string;
	} | null;
}

export interface AssignSlot {
	spool_id?: string;
	skip?: boolean;
	/** Remember the preset as this spool's filament. Defaults to true. */
	remember?: boolean;
	/** The grams it used, for a slot without them. Alone, it only sets them. */
	grams?: number;
	/** `false`: refuse (409 `would_empty`) when the spool holds less than the slot's grams. */
	allow_empty?: boolean;
}

export interface SlicerProfile {
	name: string;
	/** `#RRGGBB` this preset is the filament in, or '' for any color. */
	color_hex?: string;
	filament_id: string;
}

/** What an account may do: everything, its own inventory, or look only. */
export type Role = 'admin' | 'member' | 'viewer';

export interface User {
	id: string;
	username: string;
	role: Role;
	/** Whether the role is `admin`. */
	is_admin: boolean;
	created_at: string;
}

/** An account an admin adds. A member unless `role` says otherwise. */
export interface NewUser extends Credentials {
	role?: Role;
}

export interface AuthStatus {
	/** No accounts yet: registering creates the admin. */
	setup_needed: boolean;
	registration_enabled: boolean;
	user: User | null;
}

export interface Credentials {
	username: string;
	password: string;
}

/**
 * What an API token may do: look only, what a member can do, or whatever
 * its account can. It never does more than its account's role allows.
 */
export type TokenScope = 'read' | 'write' | 'full';

export interface ApiToken {
	id: string;
	name: string;
	scope: TokenScope;
	created_at: string;
	last_used_at: string | null;
	/** When it stops working; null for never. */
	expires_at: string | null;
	/** Past `expires_at`: it is refused until it is replaced. */
	expired: boolean;
}

export interface CreateApiToken {
	name: string;
	/** `write` when left out. */
	scope?: TokenScope;
	/** How many days it works for; left out, it doesn't expire. */
	expires_in_days?: number;
}

/** A new token with its secret, which is only shown once. */
export interface NewApiToken extends ApiToken {
	secret: string;
}

export interface AdminSettings {
	registration_enabled: boolean;
	/** Whether non-admins may point notifications and printers at local network addresses. */
	local_network_for_all: boolean;
	/** The megabytes of photos and model files each account may upload; null for no limit. */
	storage_quota_mb: number | null;
}

/** What your photos and uploaded model files take, and the limit if the admin set one. */
export interface StorageUse {
	used_bytes: number;
	quota_bytes: number | null;
}

/** How often Rollcall backs up by itself, and how many backups it keeps. */
export interface BackupSettings {
	enabled: boolean;
	interval_hours: number;
	keep: number;
	/** Check each backup after it is made. Left out of a save, it stays as it is. */
	check_after?: boolean | null;
	/** Whether a backup password is saved, so backups are encrypted. */
	password_set?: boolean;
	last_backup_at?: string | null;
	/** Why backups have been failing, and since when; null once one works. */
	last_error?: string | null;
	last_error_at?: string | null;
}

/** How the last check of a backup went. */
export interface BackupCheck {
	checked_at: string;
	ok: boolean;
	/** What was read back, or what is wrong with it. */
	detail: string | null;
}

export interface BackupFile {
	name: string;
	size_bytes: number;
	created_at: string;
	/** Protected with the backup password: restoring it needs that. */
	encrypted: boolean;
	/** Null when it was never checked. */
	check: BackupCheck | null;
}

/** The S3-compatible storage backups are copied to. The secret key is never sent back. */
export interface BackupRemote {
	enabled: boolean;
	endpoint: string | null;
	region: string | null;
	bucket: string | null;
	prefix: string | null;
	access_key: string | null;
	secret_key_set: boolean;
	/** `https://endpoint/bucket/key` rather than `https://bucket.endpoint/key`. */
	path_style: boolean;
	/** The last copy that worked: when, and which backup. */
	last_at: string | null;
	last_name: string | null;
	/** Why copying has been failing, and since when; null once one works. */
	last_error: string | null;
	last_error_at: string | null;
}

/** `PUT /admin/backups/remote`. A secret key left out keeps the saved one; empty removes it. */
export interface SaveBackupRemote {
	enabled: boolean;
	endpoint: string | null;
	region: string | null;
	bucket: string | null;
	prefix: string | null;
	access_key: string | null;
	secret_key?: string;
	path_style: boolean;
}

export interface BackupOverview {
	settings: BackupSettings;
	remote: BackupRemote;
	/** The server's BACKUP_DIR. */
	folder: string;
	backups: BackupFile[];
}

export type JobKind = 'library_scan' | 'backup' | 'backup_check';
export type JobState = 'running' | 'done' | 'failed' | 'cancelled' | 'interrupted';

/**
 * Work the server does in the background. `T` is what it makes: a
 * `LibraryScan`, a `BackupFile` or a `BackupCheck`.
 */
export interface Job<T = unknown> {
	id: string;
	owner_id: string;
	kind: JobKind | (string & {});
	state: JobState;
	/** How far along it is; `total` is 0 while that isn't known. */
	done: number;
	total: number;
	/** What it's doing now. */
	message: string | null;
	/** What it made, once it's done. */
	result: T | null;
	/** Why it failed. */
	error: string | null;
	created_at: string;
	updated_at: string;
	finished_at: string | null;
}

/** What a restore put back. */
export interface Restored {
	created_at: string;
	users: number;
	spools: number;
	photos: number;
}

/** A label design you saved; `design` is read with `normalizeDesign`. */
export interface LabelTemplate {
	id: string;
	name: string;
	design: unknown;
	updated_at: string;
}

export interface SaveLabelTemplate {
	name: string;
	design: object;
}

export type CatalogSource = 'ofd' | 'spoolmandb';

/** One color from the community filament catalog (the Open Filament Database or SpoolmanDB). */
export interface CatalogEntry {
	id: string;
	source: CatalogSource;
	brand_name: string;
	material_code: string;
	product_name: string;
	color_name: string;
	/** The first color, or the only one. */
	color_hex: string | null;
	/** Every color in order, for a filament of several. */
	color_hexes: string[];
	multi_color: MultiColor | null;
	/** What the source says, else what the name does. */
	finish: Finish | null;
	nozzle_temp_min_c: number | null;
	nozzle_temp_max_c: number | null;
	bed_temp_min_c: number | null;
	bed_temp_max_c: number | null;
	print_speed_min_mm_s: number | null;
	print_speed_max_mm_s: number | null;
	drying_temp_c: number | null;
	drying_time_min: number | null;
	density_g_cm3: number | null;
	/** HueForge transmission distance (mm). */
	td_value: number | null;
	discontinued: boolean;
	sizes: CatalogSize[];
}

export interface CatalogSize {
	weight_g: number;
	diameter_mm: number;
	/** The empty spool's weight, when known. */
	tare_g: number | null;
	discontinued: boolean;
}

export interface CatalogStatus {
	source: CatalogSource;
	/** "Open Filament Database" or "SpoolmanDB". */
	name: string;
	version: string | null;
	generated_at: string | null;
	fetched_at: string | null;
	entries: number;
}

export interface CatalogSearch {
	/** False when the catalog is turned off on the server: nothing to search. */
	enabled: boolean;
	results: CatalogEntry[];
	/** The first source that loaded; null when the catalog is off. */
	status: CatalogStatus | null;
	/** Every source that loaded. */
	sources: CatalogStatus[];
}

export type AiProvider = 'none' | 'local' | 'claude';

/** `GET /api/admin/ai`: which model reads product pages. */
export interface AiSettings {
	provider: AiProvider;
	/** Nothing was picked in Settings, so `ANTHROPIC_API_KEY` decides. */
	from_environment: boolean;
	url: string | null;
	model: string | null;
	api_key_set: boolean;
	/** `ANTHROPIC_API_KEY` is set on the server. */
	environment_key: boolean;
}

/** `PUT /api/admin/ai`. Leave `api_key` out to keep the saved one; empty removes it. */
export interface SaveAiSettings {
	provider: AiProvider;
	url?: string | null;
	model?: string | null;
	api_key?: string;
}

export type ChannelKind =
	| 'ntfy'
	| 'webhook'
	| 'email'
	| 'home_assistant'
	| 'slack'
	| 'discord'
	| 'telegram'
	| 'pushover'
	| 'gotify';

/** The events a channel picks one by one, besides low stock, prints that wait and drying due. */
export type NotificationEvent =
	| 'print_finished'
	| 'print_failed'
	| 'printer_offline'
	| 'printer_error'
	| 'humidity_high'
	| 'spool_emptied'
	| 'drying_finished'
	| 'maintenance_due'
	| 'backup_failed'
	| 'backup_ok'
	| 'update_available';

/** Where notifications go. The token is never sent back. */
export interface NotificationChannel {
	id: string;
	kind: ChannelKind;
	name: string;
	/** ntfy: the topic's address; webhook: where to POST; Home Assistant: its address. */
	url: string | null;
	/** Email: the address; Home Assistant: the notify service; webhook: `hmac` to sign the body with the token instead of sending it. */
	target: string | null;
	on_low_stock: boolean;
	on_print_pending: boolean;
	on_drying_due: boolean;
	events: NotificationEvent[];
	enabled: boolean;
	last_sent_at: string | null;
	last_error: string | null;
	created_at: string;
	token_set: boolean;
}

export interface SaveChannel {
	kind: ChannelKind;
	name: string;
	url?: string | null;
	/** Left out keeps the saved token; empty removes it. */
	token?: string;
	target?: string | null;
	on_low_stock: boolean;
	on_print_pending: boolean;
	on_drying_due: boolean;
	/** Left out, a new channel gets the server's defaults and a saved one keeps its own. */
	events?: NotificationEvent[];
	enabled: boolean;
}

/** The mail server and MQTT broker (admin), without passwords. */
export interface Integrations {
	smtp_host: string | null;
	smtp_port: number | null;
	smtp_security: 'starttls' | 'tls' | 'none';
	smtp_username: string | null;
	smtp_password_set: boolean;
	smtp_from: string | null;
	mqtt_enabled: boolean;
	mqtt_host: string | null;
	mqtt_port: number | null;
	mqtt_username: string | null;
	mqtt_password_set: boolean;
	mqtt_prefix: string;
	/** `on` checks the broker's certificate; `insecure` encrypts without checking. */
	mqtt_tls: 'off' | 'on' | 'insecure';
	/** The authority that signed the broker's certificate, as PEM. */
	mqtt_ca: string | null;
	/** `off`, `connecting`, `connected`, or `error: …`. */
	mqtt_status: string;
	/** Saved secrets are encrypted in the database (`SECRET_KEY` is set). */
	secrets_encrypted: boolean;
	/** Saved secrets that can't be read: `SECRET_KEY` is missing or changed. */
	secrets_unreadable: number;
}

export type SaveIntegrations = Omit<
	Integrations,
	| 'smtp_password_set'
	| 'mqtt_password_set'
	| 'mqtt_status'
	| 'secrets_encrypted'
	| 'secrets_unreadable'
> & {
	/** Left out keeps the saved one; empty removes it. */
	smtp_password?: string;
	mqtt_password?: string;
};

/** An MQTT topic a sensor of yours is read from. */
export interface MqttInput {
	id: string;
	topic: string;
	kind: 'humidity' | 'scale';
	spool_id: string | null;
	location_id: string | null;
	/** The spool or location, in words. */
	target: string | null;
	last_seen_at: string | null;
	/** What came of the last message: the reading, or why it wasn't used. */
	last_result: string | null;
	created_at: string;
}

export interface MqttInputs {
	/** An admin has turned the MQTT broker on. */
	broker: boolean;
	inputs: MqttInput[];
}

export interface SaveMqttInput {
	topic: string;
	kind: 'humidity' | 'scale';
	/** The spool's id or label code. */
	spool?: string | null;
	location_id?: string | null;
}

/** A filament to buy again: fewer spools left than you keep, or used up soon. */
export interface Reorder {
	filament_id: string;
	name: string;
	color_hex: string | null;
	spools_left: number;
	/** Null when it's on the list only for running out. */
	reorder_below: number | null;
	/** One of its spools, for opening its page. */
	spool_id: string | null;
	/** `count`: fewer spools than you keep. `days`: runs out soon at the pace it's used. */
	reasons: ('count' | 'days')[];
	/** The same in words: "1 of 2 spools left", "about 9 days left at 32 g a day". */
	reason: string;
	grams_left: number;
	grams_per_day: number | null;
	days_left: number | null;
}

/** How long a filament you have been using lasts. */
export interface StockForecast {
	filament_id: string;
	name: string;
	material_code: string;
	color_hex: string | null;
	spools_left: number;
	grams_left: number;
	grams_per_day: number;
	days_left: number;
	/** You said not to suggest it when it runs out. */
	skipped: boolean;
}

/** How long everything of one material lasts, all colours and brands together. */
export interface MaterialForecast {
	material_code: string;
	filaments: number;
	grams_left: number;
	grams_per_day: number;
	days_left: number;
	due: boolean;
}

export interface ReorderOutlook {
	/** Filaments running out within this many days are on the reorder list; 0 lists none by their pace. */
	days_ahead: number;
	filaments: StockForecast[];
	materials: MaterialForecast[];
}

/** How humid a location is: its newest reading and the ones before it. */
export interface LocationHumidity {
	location_id: string;
	humidity_pct: number;
	temperature_c: number | null;
	measured_at: string;
	/** Oldest first. */
	trend: number[];
}

/** One stay of an item on a printer. */
export interface WearPeriod {
	printer_id: string;
	printer_name: string;
	installed_at: string;
	removed_at: string | null;
}

/** What an item has been through while it was on a printer. */
export interface Wear {
	equipment_id: string;
	installed_since: string | null;
	/** The counters start here: when it was last replaced. */
	reset_at: string | null;
	prints: number;
	hours: number;
	grams: number;
	abrasive_grams: number;
	replace_after_hours: number | null;
	replace_after_g: number | null;
	replace_after_abrasive_g: number | null;
	due: boolean;
	due_reason: string | null;
	periods: WearPeriod[];
}

export interface SaveWear {
	replace_after_hours: number | null;
	replace_after_g: number | null;
	replace_after_abrasive_g: number | null;
	/** Since when it has been on its printer; left out, the date stays. */
	installed_since?: string | null;
}

/** One spool's stay in the dryer. */
export interface DryingSession {
	id: string;
	spool_id: string;
	spool_name: string;
	/** The same for spools that went in together. */
	batch_id: string;
	dryer_id: string | null;
	dryer_name: string | null;
	temperature_c: number | null;
	planned_min: number | null;
	started_at: string;
	ended_at: string | null;
	/** `timer` when the planned time ran out, `hand` when someone ended it. */
	ended_by: 'timer' | 'hand' | null;
	note: string | null;
	/** When the planned time is up. */
	ends_at: string | null;
}

export interface StartDrying {
	spool_ids: string[];
	/** Left out, each spool's filament says. */
	temperature_c?: number | null;
	planned_min?: number | null;
	dryer_id?: string | null;
	note?: string | null;
}

export interface SpoolDrying {
	sessions: DryingSession[];
	/** What the spool's filament (or its material) says about drying it. */
	suggested: { temperature_c: number | null; planned_min: number | null };
}

/** Whether a newer Rollcall build is out (admins only). */
export interface UpdateStatus {
	/** This build's commit; null for a build made by hand. */
	commit: string | null;
	/** `main` (releases) or `develop` (previews). */
	channel: string | null;
	/** False when the check is off or this build can't tell. */
	checking: boolean;
	checked_at: string | null;
	newer: {
		commit: string;
		changes: number;
		published_at: string | null;
		url: string;
	} | null;
}

/** One change for several spools. */
export type BatchChange =
	| { action: 'move'; location_id: string | null }
	| { action: 'status'; status: SpoolStatus }
	| { action: 'favorite'; favorite: boolean }
	| { action: 'delete' };

/** `POST /api/spools/batch`: one change to several spools. */
export type SpoolBatch = { ids: string[] } & BatchChange;

/** What a batch did, and why any spool didn't change. */
export interface BatchResult {
	changed: number;
	failed: { id: string; error: string }[];
}

/** One filament read from a pasted order email. */
export interface OrderItem {
	/** The line it was read from. */
	line: string;
	brand_name: string | null;
	material_code: string;
	color_name: string | null;
	color_hex: string | null;
	/** How it looks printed, when the line says ("Silk", "Matte"). */
	finish: Finish | null;
	/** One spool's filament weight. */
	weight_g: number | null;
	diameter_mm: number | null;
	/** Spools, counting pack sizes. */
	quantity: number;
	/** What one spool cost. */
	unit_price: number | null;
	currency: string | null;
}

/** What a scanned code is: a spool's label, or a filament you linked it to. */
export interface ScanResult {
	/** The code as kept: a 12-digit UPC is kept as its 13-digit EAN. */
	code: string;
	/** A spool whose label code this is. */
	spool_id: string | null;
	filament: {
		id: string;
		brand_name: string;
		material_code: string;
		product_name: string | null;
		color_name: string;
		color_hex: string | null;
	} | null;
	/** Your spools of that filament that aren't used up, fullest first. */
	spools: Spool[];
}

/** A model in your library: one or more printable files. */
export interface LibraryModel {
	id: string;
	name: string;
	designer: string | null;
	source_url: string | null;
	license: string | null;
	notes: string | null;
	parent_id: string | null;
	/** Where a scan found it in the library folder. */
	library_path: string | null;
	file_count: number;
	size_bytes: number;
	/** Prints logged for it. */
	print_count: number;
	created_at: string;
	updated_at: string;
	/** `/api/models/{id}/thumbnail?v=…`, under the base path via `serverUrl`. */
	thumbnail_url: string | null;
	tags: string[];
	/** Like `["3mf", "stl"]`. */
	formats: string[];
}

export interface ModelFile {
	id: string;
	model_id: string;
	source: 'upload' | 'library';
	original_name: string;
	format: string;
	size_bytes: number;
	sha256: string;
	created_at: string;
	/** `/api/model-files/{id}/file`. */
	url: string;
	/** What a sliced 3MF says each plate takes. */
	plates: SlicedPlate[];
}

export interface SlicedPlate {
	plate: number;
	/** False for a project saved without slicing: its filaments are the ones
	 *  it's set to print with, and the grams are 0. */
	sliced: boolean;
	grams: number;
	/** The slicer's estimate. */
	seconds: number | null;
	filaments: { filament_type: string | null; color_hex: string | null; grams: number }[];
}

export interface LibraryModelDetail extends LibraryModel {
	parent_name: string | null;
	files: ModelFile[];
	children: LibraryModel[];
}

export interface SaveModel {
	name: string;
	designer: string | null;
	source_url: string | null;
	license: string | null;
	notes: string | null;
	parent_id: string | null;
	tags: string[];
}

export interface ModelFilter {
	q?: string;
	tag?: string;
	designer?: string;
	license?: string;
	format?: string;
	parent_id?: string;
	sort?: 'name' | 'newest' | 'oldest' | 'size';
}

export interface FacetCount {
	name: string;
	count: number;
}

export interface ModelFacets {
	tags: FacetCount[];
	designers: FacetCount[];
	licenses: FacetCount[];
}

export interface DuplicateFiles {
	sha256: string;
	size_bytes: number;
	files: { id: string; model_id: string; model_name: string; original_name: string }[];
}

/** A model of yours that an upload would repeat. */
export interface UploadDuplicate {
	id: string;
	name: string;
	/** It has a file with the same contents. */
	same_file: boolean;
	/** It has the name the new model would get. */
	same_name: boolean;
	/** Its files with the same contents. */
	files: string[];
	/** It has files from the library folder, which an upload can't replace. */
	in_library_folder: boolean;
}

/** What `POST /api/models` with `duplicates=ask` found. */
export interface UploadConflict {
	name: string;
	/** A free name for keeping both, like `Benchy (2)`. */
	suggested_name: string;
	duplicates: UploadDuplicate[];
}

export interface ModelBatch {
	ids: string[];
	add_tags?: string[];
	remove_tags?: string[];
	designer?: string;
	license?: string;
	delete?: boolean;
}

export interface LibraryScan {
	models_added: number;
	files_added: number;
	files_removed: number;
	problems: string[];
}
