// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { SlicerAccuracy, SlicerAccuracyRow } from '#lib/api/types.ts';
import SlicerAccuracyCard from './SlicerAccuracyCard.svelte';

function row(over: Partial<SlicerAccuracyRow> = {}): SlicerAccuracyRow {
	return {
		filament_id: 'f1',
		name: 'Bambu PLA Basic · Black',
		color_hex: '#000000',
		printer_id: 'p1',
		printer_name: 'X1C',
		pairs: 3,
		weigh_ins: 4,
		slicer_g: 812,
		scale_g: 860,
		percent: 5.9,
		...over
	};
}

describe('the slicer accuracy card', () => {
	it('lists each filament and printer with the difference', () => {
		const report: SlicerAccuracy = {
			rows: [
				row(),
				row({
					filament_id: 'f2',
					name: 'Prusament PETG · Orange',
					printer_id: null,
					printer_name: null,
					weigh_ins: 2,
					pairs: 1,
					slicer_g: 100,
					scale_g: 97,
					percent: -3
				})
			],
			total: { pairs: 4, weigh_ins: 6, slicer_g: 912, scale_g: 957, percent: 4.9 },
			skipped: 0
		};
		render(SlicerAccuracyCard, { report });
		expect(screen.getByRole('heading', { name: 'Slicer accuracy' })).toBeTruthy();
		const items = screen.getAllByRole('listitem');
		expect(items).toHaveLength(2);
		expect(items[0].textContent).toContain('Bambu PLA Basic · Black');
		expect(items[0].textContent).toContain('X1C');
		expect(items[0].textContent).toMatch(/slicer 812 g, scale 860 g/);
		expect(items[0].textContent).toContain('+5.9%');
		expect(items[0].textContent).toContain('4 weigh-ins');
		expect(items[1].textContent).toContain('No single printer');
		expect(items[1].textContent).toContain('-3%');
		expect(screen.getByText(/Overall/).textContent).toContain('+4.9%');
		expect(screen.getByText(/weighed before and after/)).toBeTruthy();
		expect(screen.queryByText(/implausible/)).toBeNull();
	});

	it('says how to get data when there is none', () => {
		render(SlicerAccuracyCard, {
			report: {
				rows: [],
				total: { pairs: 0, weigh_ins: 0, slicer_g: 0, scale_g: 0, percent: null },
				skipped: 2
			}
		});
		expect(screen.getByText(/Nothing to compare in these months/).textContent).toContain(
			'Weigh a spool before and after a few prints.'
		);
		expect(screen.queryAllByRole('listitem')).toHaveLength(0);
		expect(screen.getByText('2 skipped as implausible.')).toBeTruthy();
	});
});
