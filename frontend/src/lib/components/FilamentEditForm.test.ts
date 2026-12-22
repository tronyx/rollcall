// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api } from '#lib/api/client.ts';
import type { Filament, Spool } from '#lib/api/types.ts';
import FilamentEditForm from './FilamentEditForm.svelte';

const filament = {
	id: 'f1',
	brand_name: 'Geeetech',
	material_code: 'PETG',
	product_name: null,
	color_name: 'Black',
	color_hex: '#111111',
	color_hex_secondary: null,
	color_hexes: ['#111111'],
	multi_color: null,
	finish: null,
	diameter_mm: 1.75,
	nominal_weight_g: 1000,
	typical_tare_g: null,
	nozzle_temp_min_c: 230,
	nozzle_temp_max_c: 250,
	bed_temp_min_c: null,
	bed_temp_max_c: null,
	print_speed_min_mm_s: null,
	print_speed_max_mm_s: null,
	drying_temp_c: null,
	drying_time_min: null,
	density_g_cm3: null,
	td_value: null,
	source_url: null,
	image_url: null,
	is_abrasive: false
} as unknown as Filament;

function show(othersShare: boolean) {
	const onSaved = vi.fn();
	render(FilamentEditForm, {
		filament,
		materials: [],
		spoolCount: 2,
		spoolId: 's1',
		othersShare,
		onSaved,
		onCancel: () => {}
	});
	return onSaved;
}

afterEach(() => vi.restoreAllMocks());

describe('FilamentEditForm for one spool', () => {
	it('gives this spool a filament of its own when asked', async () => {
		const own = { ...filament, id: 'f2', finish: 'matte' } as Filament;
		const change = vi
			.spyOn(api, 'changeSpoolFilament')
			.mockResolvedValue({ id: 's1', filament_id: 'f2' } as Spool);
		const get = vi.spyOn(api, 'filament').mockResolvedValue(own);
		const update = vi.spyOn(api, 'updateFilament');
		const onSaved = show(true);
		await fireEvent.click(screen.getByLabelText('Only this spool'));
		const save = screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement;
		// Nothing makes it another filament yet.
		expect(save.disabled).toBe(true);
		expect(screen.getByText(/to give this spool a filament of its own/)).toBeTruthy();
		await fireEvent.change(screen.getByLabelText('Finish'), { target: { value: 'matte' } });
		expect(save.disabled).toBe(false);
		await fireEvent.click(save);
		await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith(own));
		expect(change).toHaveBeenCalledWith('s1', expect.objectContaining({ finish: 'matte' }));
		expect(get).toHaveBeenCalledWith('f2');
		expect(update).not.toHaveBeenCalled();
	});

	it('is saved when only reading the new filament back fails', async () => {
		vi.spyOn(api, 'changeSpoolFilament').mockResolvedValue({
			id: 's1',
			filament_id: 'f2'
		} as Spool);
		vi.spyOn(api, 'filament').mockRejectedValue(new Error('timed out'));
		const onSaved = show(true);
		await fireEvent.click(screen.getByLabelText('Only this spool'));
		await fireEvent.change(screen.getByLabelText('Finish'), { target: { value: 'matte' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
		// The spool has moved: the form closes on what it holds, as the new
		// filament, and the page reads the real one again.
		await vi.waitFor(() =>
			expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({ id: 'f2', finish: 'matte' }))
		);
		expect(screen.queryByText(/Could not save/)).toBeNull();
	});

	it('changes every spool of it by default', async () => {
		const update = vi.spyOn(api, 'updateFilament').mockResolvedValue(filament);
		const change = vi.spyOn(api, 'changeSpoolFilament');
		const onSaved = show(true);
		expect((screen.getByLabelText('All 2 spools') as HTMLInputElement).checked).toBe(true);
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
		await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
		expect(update).toHaveBeenCalledWith('f1', expect.anything());
		expect(change).not.toHaveBeenCalled();
	});

	it('only warns when the other spools are all in this entry', () => {
		show(false);
		expect(screen.queryByLabelText('Only this spool')).toBeNull();
		expect(screen.getByText(/Your changes apply to all of them/)).toBeTruthy();
	});
});
