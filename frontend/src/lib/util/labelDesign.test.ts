import { describe, expect, it } from 'vitest';
import type { Spool } from '../api/types.ts';
import { fieldText, normalizeDesign, STANDARD_DESIGN } from './labelDesign.ts';

const FIELD = '0192f0a4-7b1c-7d2e-9f00-123456789abc';

const spool = {
	color_name: 'Galaxy Black',
	brand_name: 'Prusament',
	material_code: 'PLA',
	product_name: 'Galaxy',
	diameter_mm: 1.75,
	initial_weight_g: 1000,
	remaining_weight_g: 640.5,
	label_code: null,
	location_name: 'Dry box 2',
	lot_number: 'A17',
	purchase_date: '2026-03-04',
	vendor: null,
	notes: null,
	custom: [{ field_id: FIELD, name: 'Dried', kind: 'boolean', choices: [], value: 'true' }]
} as unknown as Spool;

describe('label designs', () => {
	it('keeps a good design as it is', () => {
		expect(normalizeDesign(STANDARD_DESIGN)).toEqual(STANDARD_DESIGN);
	});

	it('fixes or drops what it does not know', () => {
		const d = normalizeDesign({
			width_mm: 999,
			height_mm: 'x',
			qr: 'top',
			swatch: false,
			footer: 'text',
			lines: [
				{ field: 'brand', size: 'giant', bold: 'yes' },
				{ field: 'password' },
				{ field: 'text', text: 'Keep dry'.repeat(20) },
				{ field: `custom:${FIELD}`, size: 'sm', bold: true },
				null,
				...Array(10).fill({ field: 'color' })
			]
		});
		expect(d.width_mm).toBe(150);
		expect(d.height_mm).toBe(STANDARD_DESIGN.height_mm);
		expect(d.qr).toBe('left');
		expect(d.swatch).toBe(false);
		expect(d.footer).toBeNull();
		expect(d.lines).toHaveLength(8);
		expect(d.lines[0]).toEqual({ field: 'brand', size: 'md', bold: false });
		expect(d.lines[1].text).toHaveLength(80);
		expect(d.lines[2]).toEqual({ field: `custom:${FIELD}`, size: 'sm', bold: true });
		expect(normalizeDesign('nonsense')).toEqual({ ...STANDARD_DESIGN, lines: [], footer: null });
	});

	it('fills lines from a spool', () => {
		const t = (field: string, text?: string) => fieldText({ field, text }, spool, null);
		expect(t('product')).toBe('PLA Galaxy');
		expect(t('remaining')).toBe('641 g left');
		expect(t('code')).toBe('');
		expect(t('code_or_diameter')).toBe('1.75 mm');
		expect(t('lot')).toBe('Lot A17');
		expect(t('temps')).toBe('');
		expect(t('text', 'Hi')).toBe('Hi');
		expect(t(`custom:${FIELD}`)).toBe('Dried: yes');
		expect(t('custom:00000000-0000-0000-0000-000000000000')).toBe('');
		expect(
			fieldText({ field: 'bed' }, spool, { bed_temp_min_c: 55, bed_temp_max_c: 60 } as never)
		).toBe('bed 55–60°C');
	});
});
