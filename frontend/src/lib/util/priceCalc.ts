// What a print costs to make and what to charge for it: filament,
// electricity, the printer's wear, your time, failed prints, extras such
// as packaging, then marketplace fees, profit and sales tax. Doesn't need a
// browser.

/** One filament the print takes. */
export interface FilamentLine {
	label: string;
	grams: number;
	/** What a kilogram costs. */
	perKg: number;
}

/** An extra cost of the order, such as packaging or postage. */
export interface ExtraLine {
	label: string;
	amount: number;
}

export interface QuoteInput {
	filaments: FilamentLine[];
	/** The print time for one plate. */
	hours: number;
	/** Pieces the plate makes. Everything is shared out over them. */
	pieces: number;
	/** Plates in the order. */
	plates: number;
	watts: number | null;
	ratePerKwh: number | null;
	/** The printer's price and how many hours it lasts, for its wear. */
	printerPrice: number;
	lifespanHours: number;
	/** Nozzles, belts, build plates and repairs, per printing hour. */
	upkeepPerHour: number;
	/** Your time, per plate: getting it ready, and finishing the pieces. */
	prepMinutes: number;
	postMinutes: number;
	laborPerHour: number;
	/** Percent of prints that fail: their filament, power and wear are paid for again. */
	failurePct: number;
	/** For the whole order. */
	extras: ExtraLine[];
	/** Percent a marketplace or payment service keeps of the price. */
	feePct: number;
	/** Percent of the price that is profit. */
	marginPct: number;
	/** Sales tax or VAT on top of the price, in percent. */
	taxPct: number;
}

export interface Quote {
	filament: number;
	electricity: number;
	kwh: number | null;
	machine: number;
	labor: number;
	failures: number;
	extras: number;
	/** What the order costs you. */
	cost: number;
	/** The price before tax, with fees and profit. */
	price: number;
	fees: number;
	profit: number;
	tax: number;
	/** What the buyer pays. */
	total: number;
	pieces: number;
	/** `total` and `cost` for one piece. */
	perPiece: number;
	costPerPiece: number;
	/** Set when fees and profit add up to 100% or more, which no price covers. */
	problem: string | null;
}

const money = (n: number) => Math.round(n * 100) / 100;
const pos = (n: number) => (Number.isFinite(n) && n > 0 ? n : 0);

/** Works out the costs and the price of an order. */
export function quote(i: QuoteInput): Quote {
	const plates = Math.max(1, Math.round(pos(i.plates)));
	const pieces = Math.max(1, Math.round(pos(i.pieces))) * plates;
	const hours = pos(i.hours) * plates;

	const filament =
		i.filaments.reduce((t, f) => t + (pos(f.grams) / 1000) * pos(f.perKg), 0) * plates;
	const kwh = i.watts ? (hours * pos(i.watts)) / 1000 : null;
	const electricity = kwh != null ? kwh * pos(i.ratePerKwh ?? 0) : 0;
	const wear = i.lifespanHours > 0 ? pos(i.printerPrice) / i.lifespanHours : 0;
	const machine = hours * (wear + pos(i.upkeepPerHour));
	const labor = ((pos(i.prepMinutes) + pos(i.postMinutes)) / 60) * pos(i.laborPerHour) * plates;
	// A failed print costs its filament, power and machine time again; the
	// failures among N prints are paid for by the ones that work.
	const rate = Math.min(pos(i.failurePct), 90) / 100;
	const failures = rate > 0 ? ((filament + electricity + machine) * rate) / (1 - rate) : 0;
	const extras = i.extras.reduce((t, e) => t + pos(e.amount), 0);
	const cost = filament + electricity + machine + labor + failures + extras;

	const cut = (pos(i.feePct) + pos(i.marginPct)) / 100;
	const problem =
		cut >= 1 ? 'Fees and profit add up to 100% or more of the price, which no price covers.' : null;
	const price = cut < 1 ? cost / (1 - cut) : cost;
	const fees = cut < 1 ? (price * pos(i.feePct)) / 100 : 0;
	const profit = price - fees - cost;
	const tax = (price * pos(i.taxPct)) / 100;
	const total = price + tax;
	return {
		filament: money(filament),
		electricity: money(electricity),
		kwh: kwh != null ? Math.round(kwh * 100) / 100 : null,
		machine: money(machine),
		labor: money(labor),
		failures: money(failures),
		extras: money(extras),
		cost: money(cost),
		price: money(price),
		fees: money(fees),
		profit: money(profit),
		tax: money(tax),
		total: money(total),
		pieces,
		perPiece: money(total / pieces),
		costPerPiece: money(cost / pieces),
		problem
	};
}

/** The settings a person keeps from one quote to the next. */
export type Rates = Pick<
	QuoteInput,
	| 'printerPrice'
	| 'lifespanHours'
	| 'upkeepPerHour'
	| 'prepMinutes'
	| 'postMinutes'
	| 'laborPerHour'
	| 'failurePct'
	| 'feePct'
	| 'marginPct'
	| 'taxPct'
>;

/** Where a calculator starts: a common hobby printer, and no fees or tax. */
export const DEFAULT_RATES: Rates = {
	printerPrice: 0,
	lifespanHours: 5000,
	upkeepPerHour: 0.05,
	prepMinutes: 10,
	postMinutes: 10,
	laborPerHour: 20,
	failurePct: 10,
	feePct: 0,
	marginPct: 30,
	taxPct: 0
};

/** Saved rates read back, with anything missing or wrong from the defaults. */
export function readRates(saved: unknown): Rates {
	const out = { ...DEFAULT_RATES };
	if (saved && typeof saved === 'object') {
		for (const k of Object.keys(out) as (keyof Rates)[]) {
			const v = (saved as Record<string, unknown>)[k];
			if (typeof v === 'number' && Number.isFinite(v) && v >= 0) out[k] = v;
		}
	}
	return out;
}
