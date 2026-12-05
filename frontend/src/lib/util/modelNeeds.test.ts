import { describe, expect, it } from 'vitest';
import type { ModelFile, Print, Printer, Spool } from '../api/types';
import { checkStock, needsOf, needsSources, powerOf, totalCost } from './modelNeeds';

const spool = (id: string, o: Partial<Spool>) =>
	({
		id,
		status: 'active',
		material_code: 'PLA',
		color_hex: '#00AE42',
		remaining_weight_g: 500,
		initial_weight_g: 1000,
		purchase_price: 20,
		currency: 'USD',
		...o
	}) as Spool;

const file = {
	id: 'f1',
	plates: [
		{
			plate: 1,
			sliced: true,
			grams: 30,
			seconds: 3600,
			filaments: [
				{ filament_type: 'PLA', color_hex: '#00AE42', grams: 20 },
				{ filament_type: 'PLA', color_hex: '#000000', grams: 10 }
			]
		},
		{
			plate: 2,
			sliced: true,
			grams: 15,
			seconds: 1800,
			filaments: [{ filament_type: 'PLA', color_hex: '#00ae42', grams: 15 }]
		}
	]
} as unknown as ModelFile;

describe('needsOf', () => {
	it('lists the filaments of a 3MF that was never sliced, after the rest', () => {
		const project = {
			id: 'f2',
			plates: [
				{
					plate: 1,
					sliced: false,
					grams: 0,
					seconds: null,
					filaments: [
						{ filament_type: 'PLA', color_hex: '#00AE42', grams: 0 },
						{ filament_type: 'PETG', color_hex: '#FFFFFF', grams: 0 }
					]
				},
				{
					plate: 2,
					sliced: false,
					grams: 0,
					seconds: null,
					filaments: [{ filament_type: 'PLA', color_hex: '#00ae42', grams: 0 }]
				}
			]
		} as unknown as ModelFile;
		const sources = needsSources([project, file], []);
		expect(sources.map((s) => (s.kind === 'plates' ? s.file.id : 'print'))).toEqual(['f1', 'f2']);
		const needs = needsOf(sources[1]);
		expect(needs).toEqual([
			{ filament_type: 'PLA', color_hex: '#00AE42', grams: null },
			{ filament_type: 'PETG', color_hex: '#FFFFFF', grams: null }
		]);
		const stock = checkStock(needs, [spool('s1', { remaining_weight_g: 5 })]);
		// Any of it is enough when the grams aren't known, and there's no cost.
		expect(stock.map((n) => [n.stock, n.cost])).toEqual([
			['yes', null],
			['no', null]
		]);
	});

	it('adds up the same color across plates', () => {
		const [src] = needsSources([file], []);
		expect(needsOf(src)).toEqual([
			{ filament_type: 'PLA', color_hex: '#00AE42', grams: 35 },
			{ filament_type: 'PLA', color_hex: '#000000', grams: 10 }
		]);
		expect(needsOf({ ...src, plate: 2 } as typeof src)).toEqual([
			{ filament_type: 'PLA', color_hex: '#00ae42', grams: 15 }
		]);
	});

	it('falls back to the last print with grams', () => {
		const print = {
			slots: [
				{ grams: 12.5, status: 'logged', filament_type: 'PETG', color_hex: '#FFFFFF', spool: null },
				{ grams: 3, status: 'skipped', filament_type: 'PLA', color_hex: '#000000', spool: null }
			]
		} as unknown as Print;
		const sources = needsSources([{ ...file, plates: [] }], [print]);
		expect(sources).toHaveLength(1);
		expect(needsOf(sources[0])).toEqual([
			{ filament_type: 'PETG', color_hex: '#FFFFFF', grams: 12.5 }
		]);
	});
});

describe('checkStock', () => {
	it('says what is in stock, short or missing, and what it costs', () => {
		const spools = [
			spool('green', { color_hex: '#05B048', remaining_weight_g: 820 }),
			spool('black', { color_hex: '#000000', remaining_weight_g: 4, purchase_price: null }),
			spool('mistletoe', { color_hex: '#3F8E43', purchase_price: 30 }),
			spool('empty', { color_hex: '#FFFFFF', status: 'empty' }),
			spool('petg', { color_hex: '#FFFFFF', material_code: 'PETG' })
		];
		const [green, black, white] = checkStock(
			[
				{ filament_type: 'PLA', color_hex: '#00AE42', grams: 35 },
				{ filament_type: 'PLA', color_hex: '#000000', grams: 10 },
				{ filament_type: 'PLA', color_hex: '#FFFFFF', grams: 5 }
			],
			spools
		);
		expect(green.stock).toBe('yes');
		expect(green.spools.map((s) => s.id)).toEqual(['green']);
		expect(green.cost).toEqual({ amount: 0.7, currency: 'USD', estimate: false });
		expect(black.stock).toBe('short');
		expect(black.have).toBe(4);
		// No price on the black spool: the PLA average, (0.02 + 0.03) / 2 a gram.
		expect(black.cost).toEqual({ amount: 0.25, currency: 'USD', estimate: true });
		expect(white.stock).toBe('no');
		// White is the PLA average too: 0.13.
		expect(white.cost?.estimate).toBe(true);
		expect(totalCost([green, black, white])).toEqual({ USD: 1.08 });
	});
});

describe('powerOf', () => {
	const printers = [
		{ id: 'a', is_default: true, power_w: 120 },
		{ id: 'b', is_default: false, power_w: 300 }
	] as Printer[];
	const sliced = { ...file, plates: file.plates.map((p) => ({ ...p })) } as ModelFile;
	const [src] = needsSources([sliced], []);

	it("takes the slicer's time at the default printer's watts", () => {
		// 1 h + 0.5 h at 120 W is 0.18 kWh, at 0.15 a kWh.
		expect(powerOf(src, printers, 0.15)).toEqual({ seconds: 5400, kwh: 0.18, cost: 0.03 });
		expect(powerOf({ ...src, plate: 2 } as typeof src, printers, 0.15)?.seconds).toBe(1800);
	});

	it('uses the printer picked, or its own for a print', () => {
		expect(powerOf(src, printers, 0.2, 'b')).toEqual({ seconds: 5400, kwh: 0.45, cost: 0.09 });
		const print = { duration_s: 3600, printer_id: 'b', slots: [] } as unknown as Print;
		expect(powerOf({ kind: 'print', print }, printers, 0.2)?.cost).toBe(0.06);
	});

	it('needs a time, and watts and a rate for the cost', () => {
		expect(powerOf(src, [], 0.15)).toEqual({ seconds: 5400, kwh: null, cost: null });
		expect(powerOf(src, printers, null)?.cost).toBeNull();
		const untimed = { ...file, plates: file.plates.map((p) => ({ ...p, seconds: null })) };
		expect(powerOf({ ...src, file: untimed } as typeof src, printers, 0.15)).toBeNull();
	});
});
