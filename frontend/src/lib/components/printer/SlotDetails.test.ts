// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import type { AmsUnit, Spool, Tray } from '#lib/api/types.ts';
import SlotDetails from './SlotDetails.svelte';

vi.mock('$app/paths', () => ({
	asset: (p: string) => p,
	resolve: (p: string, params?: { id: string }) => (params ? p.replace('[id]', params.id) : p)
}));

const tray: Tray = {
	color_hex: '#38BDF8',
	filament_type: 'PLA',
	label: 'AMS 2 · slot 2',
	name: 'PLA Basic',
	position: 1,
	remain_pct: 97,
	slot: 5,
	tag: 'A1F3B2C49C',
	unit: 1
};
const unit: AmsUnit = {
	unit: 1,
	label: 'AMS 2',
	humidity_pct: 28,
	humidity_level: 1,
	temperature_c: null
};
const spool = {
	id: 's214',
	brand_name: 'Bambu Lab',
	material_code: 'PLA',
	product_name: 'PLA Basic',
	color_name: 'Cyan',
	label_code: '214',
	remaining_weight_g: 972,
	initial_weight_g: 1000
} as unknown as Spool;

describe('SlotDetails', () => {
	it('shows the filament, what is left and the linked spool', () => {
		const { container } = render(SlotDetails, { tray, unit, spool });
		const text = container.textContent ?? '';
		expect(text).toContain('PLA');
		expect(text).toContain('PLA Basic');
		expect(text).toContain('#38BDF8');
		expect(text).toContain('97% left');
		expect(text).toContain('972 g');
		expect(text).toContain('28% humidity');
		expect(screen.getByRole('link').getAttribute('href')).toBe('/spools/s214');
	});

	it('an empty tray says Empty and shows no spool link', () => {
		const { container } = render(SlotDetails, {
			tray: {
				...tray,
				color_hex: null,
				filament_type: null,
				name: null,
				remain_pct: null,
				tag: null
			},
			unit,
			spool
		});
		expect(container.textContent).toContain('Empty');
		expect(screen.queryByRole('link')).toBeNull();
	});

	it('says when no Rollcall spool is picked for the slot', () => {
		const { container } = render(SlotDetails, { tray, unit: null, spool: null });
		expect(container.textContent).toContain('None picked');
		expect(screen.queryByRole('link')).toBeNull();
	});
	it('names the ring for a slot the printer gives no name', () => {
		render(SlotDetails, { tray: { ...tray, label: '' }, index: 5, unit, spool: null });
		expect(screen.getByRole('progressbar', { name: 'Slot 6, PLA, 97% left' })).toBeTruthy();
	});

	it('names the ring of an empty slot', () => {
		render(SlotDetails, {
			tray: { ...tray, color_hex: null, filament_type: null, name: null, remain_pct: null },
			unit,
			spool: null
		});
		expect(screen.getByRole('img', { name: 'AMS 2 · slot 2, empty' })).toBeTruthy();
	});
});
