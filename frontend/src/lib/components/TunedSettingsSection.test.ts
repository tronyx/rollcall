// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Filament } from '#lib/api/types.ts';
import { emptyValues } from '#lib/util/tuned.ts';

const api = vi.hoisted(() => ({
	tuned: vi.fn(),
	printers: vi.fn(),
	saveSlicerProfile: vi.fn(async () => undefined)
}));
vi.mock('#lib/api/client.ts', async (original) => ({
	...(await original<typeof import('#lib/api/client.ts')>()),
	api
}));
const downloadProfile = vi.hoisted(() => vi.fn());
vi.mock('#lib/util/slicer.ts', async (original) => ({
	...(await original<typeof import('#lib/util/slicer.ts')>()),
	downloadProfile
}));
const loadPresets = vi.hoisted(() => vi.fn());
vi.mock('#lib/util/slicer-presets.ts', async (original) => {
	const real = await original<typeof import('#lib/util/slicer-presets.ts')>();
	loadPresets.mockImplementation(real.loadPresets);
	return { ...real, loadPresets };
});

const { default: Section } = await import('./TunedSettingsSection.svelte');

const filament = {
	id: 'f1',
	brand_name: 'eSUN',
	material_code: 'PLA+',
	product_name: 'PLA+',
	color_name: 'Black',
	color_hex: '#101010',
	diameter_mm: 1.75,
	nozzle_temp_min_c: 210,
	nozzle_temp_max_c: 230,
	bed_temp_min_c: null,
	bed_temp_max_c: null,
	density_g_cm3: null
} as unknown as Filament;

/** Opens the export form of the one set of settings, made for this printer. */
async function openExport(printer: string | null) {
	api.printers.mockResolvedValue(
		printer
			? [{ id: 'p1', name: printer, model: null, nozzle_diameter_mm: 0.4, is_default: true }]
			: []
	);
	api.tuned.mockResolvedValue([
		{
			...emptyValues(),
			id: 't1',
			printer_id: printer ? 'p1' : null,
			printer_name: printer,
			nozzle_diameter_mm: null,
			nozzle_temp_c: 215,
			notes: null,
			verified_at: null
		}
	]);
	render(Section, { filament, card: '' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Export' }));
}
const download = () => screen.getByRole('button', { name: 'Download .json' });

beforeEach(() => {
	localStorage.clear();
	downloadProfile.mockClear();
	api.saveSlicerProfile.mockClear();
});

describe('exporting tuned settings', () => {
	it('makes a complete profile for a Bambu Lab printer', async () => {
		localStorage.setItem('rollcall.slicer', 'bambu');
		await openExport('P3C');
		expect(await screen.findByText('Bambu Lab P3C 0.4 nozzle')).toBeTruthy();
		expect(screen.queryByLabelText(/Based on/)).toBeNull();
		await fireEvent.click(download());
		const [profile, name] = downloadProfile.mock.calls[0];
		expect(name).toBe('eSUN PLA+ Black @P3C (Rollcall)');
		expect(profile).toMatchObject({
			name,
			inherits: '',
			compatible_printers: ['Bambu Lab P3C 0.4 nozzle'],
			nozzle_temperature: ['215', '215']
		});
		expect(api.saveSlicerProfile).toHaveBeenCalledWith({ name, filament_id: 'f1' });
	});

	it("fills in what you didn't tune from the brand's own preset", async () => {
		localStorage.setItem('rollcall.slicer', 'orca');
		await openExport(null);
		expect(await screen.findAllByText("(the brand's preset)")).toHaveLength(2);
		await fireEvent.click(download());
		expect(downloadProfile.mock.calls[0][0]).toMatchObject({
			inherits: 'Generic PLA @System',
			nozzle_temperature: ['215'],
			filament_max_volumetric_speed: Array(6).fill('12')
		});
	});

	it('remembers the name it gave a profile without an @', async () => {
		localStorage.setItem('rollcall.slicer', 'bambu');
		await openExport('P3C');
		await screen.findByText('Bambu Lab P3C 0.4 nozzle');
		await fireEvent.input(screen.getByLabelText('Preset name'), { target: { value: 'Mine' } });
		await fireEvent.click(download());
		const name = 'Mine @Bambu Lab P3C 0.4 nozzle';
		expect(downloadProfile.mock.calls[0][1]).toBe(name);
		expect(api.saveSlicerProfile).toHaveBeenCalledWith({ name, filament_id: 'f1' });
	});

	it("builds on OrcaSlicer's own preset for a printer it doesn't have", async () => {
		await openExport('P3C');
		const base = (await screen.findByLabelText(/Based on/)) as HTMLInputElement;
		expect(base.value).toBe('Generic PLA @System');
		await fireEvent.click(download());
		expect(downloadProfile.mock.calls[0][0]).toMatchObject({ inherits: 'Generic PLA @System' });
	});

	it("doesn't read the presets for other printers", async () => {
		loadPresets.mockClear();
		await openExport('Prusa MK4');
		expect(screen.getByLabelText(/Based on/)).toBeTruthy();
		expect(loadPresets).not.toHaveBeenCalled();
	});

	it("builds on the slicer's own preset when its presets can't be read", async () => {
		loadPresets.mockRejectedValueOnce(new Error('offline'));
		localStorage.setItem('rollcall.slicer', 'bambu');
		await openExport('P3C');
		const base = (await screen.findByLabelText(/Based on/)) as HTMLInputElement;
		expect(base.value).toBe('Generic PLA @BBL P3C');
		await fireEvent.click(download());
		expect(downloadProfile.mock.calls[0][0]).toMatchObject({ inherits: 'Generic PLA @BBL P3C' });
	});
});
