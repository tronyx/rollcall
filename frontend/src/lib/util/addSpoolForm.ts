// The "Add spool" form's values, and how it is filled in from a product
// page, a label, a tag or a catalog pick.
import type {
	AcquisitionKind,
	CatalogEntry,
	CatalogSize,
	FilamentLook,
	Finish,
	MultiColor,
	ParseDraft,
	SpoolStatus
} from '#lib/api/types.ts';
import { storeName } from '#lib/util/format.ts';
import { materialCode } from '#lib/util/finish.ts';
import { colorList } from '#lib/util/swatch.ts';

export type Form = {
	brand_name: string;
	material_code: string;
	product_name: string;
	color_name: string;
	colors: string[];
	finish: Finish | null;
	multi_color: MultiColor | null;
	diameter_mm: number;
	nozzle_temp_min_c: number | null;
	nozzle_temp_max_c: number | null;
	bed_temp_min_c: number | null;
	bed_temp_max_c: number | null;
	print_speed_min_mm_s: number | null;
	print_speed_max_mm_s: number | null;
	drying_temp_c: number | null;
	drying_time_h: number | null;
	image_url: string;
	source_url: string;
	spool_count: number | null;
	initial_weight_g: number | null;
	remaining_weight_g: number | null;
	tare_weight_g: number | null;
	is_refill: boolean;
	purchase_price: number | null;
	purchase_date: string;
	vendor: string;
	acquisition: AcquisitionKind;
	discounted: boolean;
	discount_note: string;
	location_id: string;
	status: SpoolStatus;
	label_code: string;
	lot_number: string;
	notes: string;
};

const today = () => new Date().toISOString().slice(0, 10);

/** A blank form; `shelfId` is the Shelf, once it's known, or ''. */
export const emptyForm = (shelfId: string): Form => ({
	brand_name: '',
	material_code: 'PLA',
	product_name: '',
	color_name: '',
	colors: [],
	finish: null,
	multi_color: null,
	diameter_mm: 1.75,
	nozzle_temp_min_c: null,
	nozzle_temp_max_c: null,
	bed_temp_min_c: null,
	bed_temp_max_c: null,
	print_speed_min_mm_s: null,
	print_speed_max_mm_s: null,
	drying_temp_c: null,
	drying_time_h: null,
	image_url: '',
	source_url: '',
	spool_count: 1,
	initial_weight_g: 1000,
	remaining_weight_g: null,
	tare_weight_g: null,
	is_refill: false,
	purchase_price: null,
	purchase_date: today(),
	vendor: '',
	acquisition: 'bought',
	discounted: false,
	discount_note: '',
	// The Shelf, once it's known; a link, catalog pick or label keeps it.
	location_id: shelfId,
	status: 'sealed',
	label_code: '',
	lot_number: '',
	notes: ''
});

/** A number field's value, or null when it's empty. */
export const num = (v: number | null | undefined) =>
	v === null || v === undefined || Number.isNaN(v) ? null : v;
/** A text field's value, trimmed, or null when it's blank. */
export const text = (v: string) => (v.trim() ? v.trim() : null);

/** Hours to the tenth from minutes, as the form shows a drying time. */
const hours = (min: number) => Math.round((min / 60) * 10) / 10;

/** A fresh form filled in from what a page, label or tag said. */
export function formFromDraft(
	d: ParseDraft & FilamentLook,
	finalUrl: string | null,
	shelfId: string
): Form {
	const f = emptyForm(shelfId);
	return {
		...f,
		brand_name: d.brand_name ?? '',
		// A material that isn't in the list yet is added with the spool.
		material_code: (d.material_code && materialCode(d.material_code)) || f.material_code,
		product_name: d.product_name ?? '',
		color_name: d.color_name ?? '',
		colors: colorList(d),
		finish: d.finish ?? null,
		multi_color: d.multi_color ?? null,
		diameter_mm: d.diameter_mm ?? 1.75,
		nozzle_temp_min_c: d.nozzle_temp_min_c,
		nozzle_temp_max_c: d.nozzle_temp_max_c,
		bed_temp_min_c: d.bed_temp_min_c,
		bed_temp_max_c: d.bed_temp_max_c,
		print_speed_min_mm_s: d.print_speed_min_mm_s,
		print_speed_max_mm_s: d.print_speed_max_mm_s,
		drying_temp_c: d.drying_temp_c,
		drying_time_h: d.drying_time_min != null ? hours(d.drying_time_min) : null,
		image_url: d.image_url ?? '',
		// The page it was read from; a catalog match has none, so you can paste one.
		source_url: finalUrl ?? f.source_url,
		initial_weight_g: d.nominal_weight_g ?? 1000,
		purchase_price: d.price,
		// Where the link came from, such as "amazon.com".
		vendor: storeName(finalUrl)
	};
}

/** A catalog filament and size, as a draft to fill the form from. */
export function catalogDraft(e: CatalogEntry, size: CatalogSize | null): ParseDraft & FilamentLook {
	return {
		...e,
		title: null,
		image_url: null,
		diameter_mm: size?.diameter_mm ?? null,
		nominal_weight_g: size?.weight_g ?? null,
		price: null,
		currency: null,
		lot_number: null
	};
}

/**
 * Adds what only the label knows to a form filled in from the catalog: the
 * lot number, and any setting the catalog leaves out.
 */
export function fillFromLabel(form: Form, d: ParseDraft, size: CatalogSize | null) {
	form.lot_number = d.lot_number ?? '';
	const fill = [
		'nozzle_temp_min_c',
		'nozzle_temp_max_c',
		'bed_temp_min_c',
		'bed_temp_max_c',
		'drying_temp_c'
	] as const;
	for (const k of fill) if (form[k] == null && d[k] != null) form[k] = d[k];
	if (form.drying_time_h == null && d.drying_time_min != null)
		form.drying_time_h = hours(d.drying_time_min);
	if (!size && d.nominal_weight_g) form.initial_weight_g = d.nominal_weight_g;
}

/**
 * Whether the form is still the catalog filament picked: one renamed after
 * the pick is another filament, not that box.
 */
export function stillPicked(form: Form, picked: CatalogEntry | null): boolean {
	const same = (a: string | null | undefined, b: string | null | undefined) =>
		(a ?? '').trim().toLowerCase() === (b ?? '').trim().toLowerCase();
	return (
		picked != null &&
		same(form.brand_name, picked.brand_name) &&
		same(form.material_code, picked.material_code) &&
		same(form.product_name, picked.product_name) &&
		same(form.color_name, picked.color_name)
	);
}

/** The drying temperature and time from the form, or why they can't be used. */
export function dryingValues(
	form: Form
): { temperature: number | null; minutes: number | null } | string {
	const t = num(form.drying_temp_c);
	const h = num(form.drying_time_h);
	if (t != null && !(t >= 20 && t <= 150)) return 'The drying temperature is between 20 and 150°C.';
	const minutes = h != null && h > 0 ? Math.round(h * 60) : null;
	if (minutes != null && minutes > 7 * 24 * 60)
		return 'The drying time is at most a week (168 hours).';
	return { temperature: t, minutes };
}
