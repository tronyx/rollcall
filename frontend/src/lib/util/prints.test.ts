import { describe, expect, it } from 'vitest';
import type { Print, PrintSlot, Spool } from '../api/types';
import {
	colorDistance,
	gcodeSummary,
	lotWarning,
	mixedLots,
	printCost,
	printLotMix,
	printTotal,
	skippedText,
	sortByName,
	spoolChoices,
	spoolLabel,
	spoolsToLogFrom,
	spoolWhere,
	tempName
} from './prints';

describe('gcodeSummary', () => {
	it('keeps the header, the config and the totals', () => {
		const g = [
			'; HEADER_BLOCK_START',
			'; BambuStudio 02.04.00.70',
			'; HEADER_BLOCK_END',
			'G1 X1 Y1',
			';TYPE:Outer wall',
			'; FEATURE: Inner wall',
			'; CONFIG_BLOCK_START\r',
			'; filament_type = PLA',
			'; CONFIG_BLOCK_END',
			'G1 X2',
			'; filament used [g] = 1.2'
		].join('\n');
		expect(gcodeSummary(g)).toBe(
			[
				'; HEADER_BLOCK_START',
				'; BambuStudio 02.04.00.70',
				'; HEADER_BLOCK_END',
				'; CONFIG_BLOCK_START',
				'; filament_type = PLA',
				'; CONFIG_BLOCK_END',
				'; filament used [g] = 1.2',
				''
			].join('\n')
		);
	});
});

const spool = (id: string, o: Partial<Spool>) =>
	({
		id,
		filament_id: `f-${id}`,
		status: 'active',
		material_code: 'PLA',
		color_hex: '#000000',
		brand_name: 'B',
		product_name: null,
		color_name: id,
		label_code: null,
		...o
	}) as Spool;

const slot = (o: Partial<PrintSlot>) =>
	({
		slot: 1,
		grams: 1,
		profile_name: null,
		filament_type: 'PETG',
		color_hex: '#FF0000',
		status: 'pending',
		spool_id: null,
		weight_event_id: null,
		profile_filament_id: null,
		spool: null,
		...o
	}) as PrintSlot;

describe('spoolChoices', () => {
	const spools = [
		spool('pla-red', { color_hex: '#FF0000' }),
		spool('petg-black', { material_code: 'PETG' }),
		spool('petg-red', { material_code: 'PETG', color_hex: '#EE1111' }),
		spool('petg-red-sealed', { material_code: 'PETG', color_hex: '#FF0000', status: 'sealed' }),
		spool('empty', { material_code: 'PETG', color_hex: '#FF0000', status: 'empty' })
	];
	it('ranks material, then color, with open just ahead of sealed', () => {
		expect(spoolChoices(slot({}), spools).map((s) => s.id)).toEqual([
			'petg-red',
			'petg-red-sealed',
			'petg-black',
			'pla-red'
		]);
	});
	it('passes over spools without enough left', () => {
		const few = [
			spool('petg-red-low', { material_code: 'PETG', color_hex: '#FF0000', remaining_weight_g: 5 }),
			spool('petg-black', { material_code: 'PETG' })
		];
		expect(spoolChoices(slot({ grams: 40 }), few)[0].id).toBe('petg-black');
	});
	it('prefers the brand the preset names', () => {
		const two = [
			spool('generic', { material_code: 'PETG', color_hex: '#FF0000' }),
			spool('prusament', {
				material_code: 'PETG',
				color_hex: '#000000',
				brand_name: 'Prusament'
			})
		];
		expect(spoolChoices(slot({ profile_name: 'Prusament PETG' }), two)[0].id).toBe('prusament');
	});
	it('puts the known filament first', () => {
		expect(spoolChoices(slot({ profile_filament_id: 'f-pla-red' }), spools)[0].id).toBe('pla-red');
	});
});

describe('labels', () => {
	it('formats', () => {
		expect(
			spoolLabel({
				brand_name: 'Bambu Lab',
				material_code: 'PLA',
				product_name: 'PLA Basic',
				color_name: 'Jade White',
				label_code: 'R-0001'
			})
		).toBe('Bambu Lab PLA Basic · Jade White · #R-0001');
		// A product name that doesn't say the material comes after it, with no
		// brackets, so the material is in the same place on every row.
		const galaxy = {
			brand_name: 'Polymaker',
			material_code: 'PETG',
			product_name: 'PolyLite',
			color_name: 'Galaxy Blue',
			label_code: null
		};
		expect(spoolLabel(galaxy)).toBe('Polymaker PETG PolyLite · Galaxy Blue');
		expect(spoolLabel({ ...galaxy, product_name: null })).toBe('Polymaker PETG · Galaxy Blue');
		expect(spoolLabel({ ...galaxy, product_name: 'petg-cf pro' })).toBe(
			'Polymaker petg-cf pro · Galaxy Blue'
		);
		// "Replay" has "PLA" in it, but not as a word.
		expect(spoolLabel({ ...galaxy, material_code: 'PLA', product_name: 'Replay' })).toBe(
			'Polymaker PLA Replay · Galaxy Blue'
		);
		expect(spoolLabel({ ...galaxy, material_code: 'PA6-CF', product_name: 'Fiberon PA6-CF' })).toBe(
			'Polymaker Fiberon PA6-CF · Galaxy Blue'
		);
		expect(colorDistance('#000000', '#000000')).toBe(0);
		expect(colorDistance(null, '#000000')).toBe(500);
	});
});

describe('sortByName', () => {
	const s = (brand_name: string, color_name: string, label_code: string | null = null) => ({
		brand_name,
		material_code: 'PLA',
		product_name: null,
		color_name,
		label_code
	});

	it('sorts by brand, color and label, ignoring case and numbering naturally', () => {
		const list = [
			s('eSun', 'Red'),
			s('Bambu Lab', 'White', 'A10'),
			s('bambu lab', 'White', 'A2'),
			s('Bambu Lab', 'Black')
		];
		expect(
			sortByName(list).map((x) => `${x.brand_name} ${x.color_name} ${x.label_code ?? ''}`.trim())
		).toEqual(['Bambu Lab Black', 'bambu lab White A2', 'Bambu Lab White A10', 'eSun Red']);
	});
});

describe('printTotal', () => {
	const print = (power: number | null, currency = 'USD') =>
		({
			power_cost: power,
			power_currency: power == null ? null : currency,
			slots: [
				{ status: 'logged', cost: 1.2, currency: 'USD' },
				// Its spool was deleted: what it cost is kept on the slot.
				{ status: 'logged', cost: 0.31, currency: 'USD', spool: null }
			]
		}) as unknown as Print;

	it('adds the filament and the electricity', () => {
		expect(printTotal(print(0.18))).toEqual({ amount: 1.69, currency: 'USD', partial: false });
	});

	it('needs both, in one currency', () => {
		expect(printTotal(print(null))).toBeNull();
		expect(printTotal(print(0.18, 'EUR'))).toBeNull();
	});
});

describe('printCost', () => {
	const print = (slots: object[]) => ({ slots }) as unknown as Print;

	it('adds what each slot cost when it was taken, spool or no spool', () => {
		expect(
			printCost(
				print([
					{ status: 'logged', cost: 2, currency: 'USD', spool: { cost: 9, currency: 'USD' } },
					{ status: 'logged', cost: 0.5, currency: 'USD', spool: null }
				])
			)
		).toEqual({ amount: 2.5, currency: 'USD', partial: false });
	});

	it('says when some filament has no cost, and leaves skipped slots out', () => {
		expect(
			printCost(
				print([
					{ status: 'logged', cost: 1, currency: 'EUR' },
					{ status: 'logged', cost: null, currency: null },
					{ status: 'skipped', cost: null, currency: null }
				])
			)
		).toEqual({ amount: 1, currency: 'EUR', partial: true });
	});

	it('is nothing without a cost, or across currencies', () => {
		expect(printCost(print([{ status: 'pending', cost: null, currency: null }]))).toBeNull();
		expect(
			printCost(
				print([
					{ status: 'logged', cost: 1, currency: 'EUR' },
					{ status: 'logged', cost: 1, currency: 'USD' }
				])
			)
		).toBeNull();
	});

	it('rounds the sum, not the parts', () => {
		expect(
			printCost(
				print([
					{ status: 'logged', cost: 0.004, currency: 'USD' },
					{ status: 'logged', cost: 0.004, currency: 'USD' },
					{ status: 'logged', cost: 0.004, currency: 'USD' }
				])
			)
		).toEqual({ amount: 0.01, currency: 'USD', partial: false });
	});
});

describe('tempName', () => {
	it("spots the slicer's temporary file names", () => {
		expect(tempName('.46884.0')).toBe(true);
		expect(tempName('Santa Puzzle_Santa Base')).toBe(false);
		// A model really called 90160 is a name.
		expect(tempName('90160')).toBe(false);
		expect(tempName('...')).toBe(false);
	});
});

describe('telling spools apart', () => {
	const s = (
		color_name: string,
		status: string,
		access = 'owner',
		location: string | null = null
	) => ({
		brand_name: 'Bambu Lab',
		material_code: 'PLA',
		product_name: null,
		color_name,
		label_code: null,
		status,
		access,
		location_name: location
	});

	it('says the material, the place and whether it is open', () => {
		expect(spoolWhere(s('Black', 'active', 'owner', 'AMS Slot 2'))).toBe('PLA · AMS Slot 2 · open');
		expect(spoolWhere(s('Black', 'sealed'))).toBe('PLA · No location · sealed');
		expect(spoolWhere({ ...s('Black', 'drying', 'edit', 'Shelf'), owner_username: 'alice' })).toBe(
			"PLA · Shelf · drying · alice's"
		);
	});

	it('says the printer slot of a loaded spool instead of its location', () => {
		const loaded = (...slots: [string, number][]) => ({
			...s('Black', 'active', 'owner', 'Shelf'),
			in_printers: slots.map(([printer_name, slot]) => ({ printer_name, slot }))
		});
		expect(spoolWhere(loaded(['X1C', 1]))).toBe('PLA · X1C slot 2 · open');
		expect(spoolWhere(loaded(['X1C', 0], ['MK4', 3]))).toBe('PLA · X1C slot 1, MK4 slot 4 · open');
		expect(spoolWhere(loaded())).toBe('PLA · Shelf · open');
	});

	it('offers open spools first, and none that are used up or view only', () => {
		const list = [
			s('White', 'sealed'),
			s('Red', 'empty'),
			s('Green', 'active', 'view'),
			s('Blue', 'drying'),
			s('Yellow', 'active'),
			s('Black', 'active', 'edit')
		];
		expect(spoolsToLogFrom(list).map((x) => x.color_name)).toEqual([
			'Black',
			'Yellow',
			'Blue',
			'White'
		]);
	});
});

describe('skippedText', () => {
	const at = (objects_skipped: number, skipped_at: number | null, skipped_grams: number | null) =>
		skippedText({ objects_skipped, skipped_at, skipped_grams });

	it('says nothing when nothing was skipped', () => {
		expect(at(0, null, null)).toBeNull();
	});

	it('gives the estimate from when it was skipped', () => {
		expect(at(1, 12, 0.4)).toBe('1 object skipped at 12%, about 0.4 g less');
		expect(at(3, 20, 6)).toBe('3 objects skipped from 20%, about 6 g less');
	});

	it('gives what Klipper measured for the whole print, without a percent', () => {
		expect(at(1, null, 0.4)).toBe('1 object skipped, used 0.4 g less than sliced');
		expect(at(2, null, null)).toBe('2 objects skipped');
	});

	it('tells no grams when none were saved', () => {
		expect(at(1, 80, 0)).toBe('1 object skipped at 80%');
		expect(at(1, null, 0)).toBe('1 object skipped');
	});
});

describe('mixedLots', () => {
	const spool = (filament_id: string, lot_number: string | null) =>
		({
			filament_id,
			lot_number,
			brand_name: 'Bambu Lab',
			material_code: 'PLA',
			product_name: 'PLA Basic',
			color_name: 'Black'
		}) as Spool;

	it('names a filament taken from two lots, with both lots', () => {
		expect(mixedLots([spool('f1', 'A123'), spool('f1', ' B456 ')])).toEqual([
			{ name: 'Bambu Lab PLA Basic · Black', lots: ['A123', 'B456'] }
		]);
	});

	it('takes the same lot written another way as one lot', () => {
		expect(mixedLots([spool('f1', 'A123'), spool('f1', ' a123 ')])).toEqual([]);
	});

	it('never counts a spool without a lot', () => {
		expect(mixedLots([spool('f1', 'A123'), spool('f1', null), spool('f1', ' ')])).toEqual([]);
	});

	it('leaves different filaments, one spool, and gaps alone', () => {
		expect(mixedLots([spool('f1', 'A123'), spool('f2', 'B456')])).toEqual([]);
		expect(mixedLots([spool('f1', 'A123')])).toEqual([]);
		expect(mixedLots([null, undefined, spool('f1', 'A123')])).toEqual([]);
	});
});

describe('lotWarning', () => {
	it('says which filament and lots, and that the color may differ', () => {
		expect(lotWarning([{ name: 'Bambu Lab PLA Basic · Black', lots: ['A123', 'B456'] }])).toBe(
			'Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ.'
		);
		expect(lotWarning([])).toBeNull();
	});

	it('lists each filament', () => {
		expect(
			lotWarning([
				{ name: 'A', lots: ['1', '2'] },
				{ name: 'B', lots: ['3', '4'] }
			])
		).toBe('Spools from different lots: A (lots 1, 2); B (lots 3, 4). Color may differ.');
	});
});

describe('printLotMix', () => {
	const spool = (id: string, lot_number: string | null) =>
		({
			id,
			filament_id: 'f1',
			lot_number,
			brand_name: 'Bambu Lab',
			material_code: 'PLA',
			product_name: null,
			color_name: 'Black'
		}) as Spool;

	it('takes logged slots from their spool and waiting ones from the pick', () => {
		const p = {
			slots: [
				{ slot: 1, status: 'logged', spool: spool('a', 'A123') },
				{ slot: 2, status: 'pending', spool: null },
				{ slot: 3, status: 'skipped', spool: spool('c', 'C789') }
			]
		} as unknown as Print;
		expect(printLotMix(p, () => spool('b', 'B456'))).toEqual([
			{ name: 'Bambu Lab PLA · Black', lots: ['A123', 'B456'] }
		]);
		expect(printLotMix(p, () => spool('b', 'a123'))).toEqual([]);
		expect(printLotMix(p, () => undefined)).toEqual([]);
	});

	it('passes over a logged slot whose spool was deleted', () => {
		const p = {
			slots: [
				{ slot: 1, status: 'logged', spool: spool('a', 'A123') },
				{ slot: 2, status: 'logged', spool: null },
				{ slot: 3, status: 'logged', spool: spool('c', 'C789') }
			]
		} as unknown as Print;
		expect(printLotMix(p, () => undefined)).toEqual([
			{ name: 'Bambu Lab PLA · Black', lots: ['A123', 'C789'] }
		]);
		p.slots.pop();
		expect(printLotMix(p, () => undefined)).toEqual([]);
	});
});
