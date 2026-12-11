import { describe, expect, it } from 'vitest';
import type { Equipment } from '../api/types';
import {
	filterEquipment,
	fittedByPrinter,
	nozzleSetters,
	KIND_SUGGESTIONS,
	kindLabel,
	makerLine,
	partKind,
	printerLine,
	specLine,
	usedIds
} from './equipment';

describe('equipment', () => {
	it('suggests kinds for each category', () => {
		expect(KIND_SUGGESTIONS.equipment).toContain('Nozzle');
		expect(KIND_SUGGESTIONS.accessory).toContain('Build plate');
	});

	it('joins brand and model', () => {
		expect(makerLine({ brand_name: 'Bambu Lab', model: 'H2D-NZ-04' })).toBe(
			'Bambu Lab · H2D-NZ-04'
		);
		expect(makerLine({ brand_name: 'Prusa', model: null })).toBe('Prusa');
		expect(makerLine({ brand_name: null, model: null })).toBeNull();
	});

	it('collects the brands and printers in use', () => {
		const ids = usedIds([
			{ brand_id: 'b1', printer_id: null },
			{ brand_id: null, printer_id: 'p1' },
			{ brand_id: 'b1', printer_id: 'p2' }
		]);
		expect([...ids.brands]).toEqual(['b1']);
		expect([...ids.printers].sort()).toEqual(['p1', 'p2']);
	});

	it('filters like the API', () => {
		const item = (o: Partial<Equipment>) =>
			({
				category: 'equipment',
				brand_id: null,
				printer_id: null,
				retired: false,
				kind: null,
				model: null,
				brand_name: null,
				notes: null,
				name: '',
				...o
			}) as Equipment;
		const items = [
			item({ name: 'Nozzle', brand_id: 'b1', printer_id: 'p1' }),
			item({ name: 'PEI sheet', category: 'accessory', printer_id: 'p2' }),
			item({ name: 'Cutters', category: 'accessory', notes: 'Hakko' }),
			item({ name: 'Old nozzle', printer_id: 'p1', retired: true })
		];
		const names = (f: object) => filterEquipment(items, f).map((e) => e.name);
		expect(names({})).toEqual(['Nozzle', 'PEI sheet', 'Cutters']);
		expect(names({ category: 'accessory' })).toEqual(['PEI sheet', 'Cutters']);
		expect(names({ brand_id: 'b1' })).toEqual(['Nozzle']);
		expect(names({ printer: 'p1' })).toEqual(['Nozzle']);
		expect(names({ printer: 'p1', include_retired: true })).toEqual(['Nozzle', 'Old nozzle']);
		expect(names({ printer: 'none' })).toEqual(['Cutters']);
		expect(names({ q: 'hakko' })).toEqual(['Cutters']);
	});
});

describe('kindLabel', () => {
	it('reads codes as words and keeps what people typed', () => {
		expect(kindLabel('BUILD_PLATE')).toBe('Build plate');
		expect(kindLabel('AMS unit')).toBe('AMS unit');
		expect(kindLabel('nozzle')).toBe('Nozzle');
		expect(kindLabel('  ')).toBeNull();
		expect(kindLabel(null)).toBeNull();
	});
});

describe('what is on a printer', () => {
	const part = (over: Partial<Equipment>) =>
		({
			id: 'e',
			name: 'Nozzle',
			kind: null,
			printer_id: 'p1',
			printer_name: 'X1C',
			installed: false,
			retired: false,
			nozzle_diameter_mm: null,
			plate_surface: null,
			...over
		}) as Equipment;

	it('tells a nozzle and a plate by kind or name', () => {
		expect(partKind({ kind: 'Nozzle', name: 'Hardened steel' })).toBe('nozzle');
		expect(partKind({ kind: 'HOT_END', name: 'Spare' })).toBe('nozzle');
		expect(partKind({ kind: null, name: 'Complete hotend 0.6' })).toBe('nozzle');
		expect(partKind({ kind: 'Build plate', name: 'Textured PEI' })).toBe('plate');
		expect(partKind({ kind: null, name: 'Smooth sheet' })).toBe('plate');
		expect(partKind({ kind: 'Tool', name: 'Scraper' })).toBeNull();
	});

	it('shows the size or the surface', () => {
		expect(specLine({ nozzle_diameter_mm: 0.6, plate_surface: null })).toBe('0.6 mm');
		expect(specLine({ nozzle_diameter_mm: null, plate_surface: 'Textured PEI' })).toBe(
			'Textured PEI'
		);
		expect(specLine({ nozzle_diameter_mm: null, plate_surface: null })).toBeNull();
	});

	it('says whether a part is on the printer or only for it', () => {
		expect(printerLine({ printer_name: 'X1C', installed: true })).toBe('On X1C now');
		expect(printerLine({ printer_name: 'X1C', installed: false })).toBe('For X1C');
		expect(printerLine({ printer_name: null, installed: false })).toBe('Any printer');
	});

	it('lists what is fitted, without spares and retired parts', () => {
		const items = [
			part({ id: 'a', name: 'Hardened nozzle', installed: true, nozzle_diameter_mm: 0.6 }),
			part({ id: 'b', name: 'Brass nozzle 0.4 mm', installed: true, nozzle_diameter_mm: 0.4 }),
			part({ id: 'c', name: 'Spare nozzle', nozzle_diameter_mm: 0.2 }),
			part({ id: 'd', name: 'Old plate', installed: true, retired: true }),
			part({ id: 'f', name: 'Plate', installed: true, printer_id: 'p2', plate_surface: 'PEI' })
		];
		expect(fittedByPrinter(items)).toEqual({
			p1: ['Hardened nozzle (0.6 mm)', 'Brass nozzle 0.4 mm'],
			p2: ['Plate (PEI)']
		});
	});
});

describe('nozzleSetters', () => {
	const item = (over: Partial<Equipment>): Equipment =>
		({
			id: 'x',
			name: 'Nozzle',
			printer_id: 'p1',
			installed: true,
			retired: false,
			nozzle_hardened: true,
			updated_at: '2026-12-01T00:00:00Z',
			...over
		}) as Equipment;

	it('names the last-saved installed nozzle that says whether it is hardened', () => {
		expect(
			nozzleSetters([
				item({ name: 'Old brass', nozzle_hardened: false }),
				item({ name: 'Hardened 0.6', updated_at: '2026-12-05T00:00:00Z' }),
				item({ name: 'Spare', installed: false, updated_at: '2026-12-09T00:00:00Z' }),
				item({ name: 'Plain hotend', nozzle_hardened: null, updated_at: '2026-12-09T00:00:00Z' }),
				item({ name: 'Retired', retired: true, updated_at: '2026-12-09T00:00:00Z' })
			])
		).toEqual({ p1: 'Hardened 0.6' });
	});
});
