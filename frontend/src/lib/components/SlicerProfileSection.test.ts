// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Filament, TunedSettings } from '#lib/api/types.ts';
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

const { default: Section } = await import('./SlicerProfileSection.svelte');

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
const printer = (id: string, name: string, nozzle = 0.4, is_default = false) => ({
	id,
	name,
	model: null,
	nozzle_diameter_mm: nozzle,
	is_default
});
const tuned = (values: Partial<TunedSettings>) => ({
	...emptyValues(),
	id: 't',
	printer_id: null,
	nozzle_diameter_mm: null,
	notes: null,
	...values
});

async function open(
	slicer: 'bambu' | 'orca',
	props: { filament?: Filament; readonly?: boolean } = {}
) {
	localStorage.setItem('rollcall.slicer', slicer);
	render(Section, { filament, card: '', ...props });
	await fireEvent.click(screen.getByRole('button', { name: 'Make a profile' }));
}
const button = () => screen.findByRole('button', { name: 'Download .json' });
const got = () => downloadProfile.mock.calls[0][0];

beforeEach(() => {
	localStorage.clear();
	downloadProfile.mockClear();
	loadPresets.mockClear();
	api.saveSlicerProfile.mockClear();
	api.printers
		.mockReset()
		.mockResolvedValue([printer('a', 'A1 mini'), printer('p', 'P3C', 0.4, true)]);
	api.tuned.mockReset().mockResolvedValue([]);
});

describe('the slicer profile section', () => {
	it('reads nothing until it is asked for a profile', () => {
		render(Section, { filament, card: '' });
		expect(loadPresets).not.toHaveBeenCalled();
		expect(api.tuned).not.toHaveBeenCalled();
	});

	it('makes one for the default printer, named after the product', async () => {
		await open('bambu');
		await fireEvent.click(await button());
		const name = 'eSUN PLA+ @Bambu Lab P3C 0.4 nozzle';
		expect(downloadProfile).toHaveBeenCalledWith(expect.anything(), name);
		expect(got()).toMatchObject({
			name,
			inherits: '',
			compatible_printers: ['Bambu Lab P3C 0.4 nozzle'],
			nozzle_temperature: ['220', '220']
		});
		expect(got()).not.toHaveProperty('filament_colour');
		expect(api.saveSlicerProfile).toHaveBeenCalledWith({
			name,
			color_hex: '#101010',
			filament_id: 'f1'
		});
	});

	it("uses the brand's own preset, and says which one", async () => {
		await open('bambu');
		await fireEvent.click(await button());
		// Made for any printer. The slicer's own is 0.4 mm of retraction, and stays.
		expect(got()).toMatchObject({
			filament_max_volumetric_speed: ['12', '12'],
			filament_flow_ratio: ['0.98', '0.98'],
			filament_retraction_length: ['0.4', '0.4']
		});
		expect(screen.getAllByText('the brand')).toHaveLength(2);
		expect(screen.getByText('eSUN PLA+ @System')).toBeTruthy();

		// This printer has one of its own.
		await fireEvent.change(screen.getByLabelText('Printer'), { target: { value: 'a' } });
		await fireEvent.click(await button());
		expect(downloadProfile.mock.calls[1][0]).toMatchObject({
			filament_max_volumetric_speed: ['16'],
			hot_plate_temp: ['60'],
			textured_plate_temp: ['65']
		});
		expect(screen.getByText('eSUN PLA+ @BBL A1M')).toBeTruthy();
	});

	it("doesn't mention a brand's preset when there is none", async () => {
		await open('bambu', { filament: { ...filament, brand_name: 'Nobody' } });
		await button();
		expect(screen.queryByText(/brand's preset/)).toBeNull();
	});

	it('uses your tuned settings for the printer and nozzle', async () => {
		api.tuned.mockResolvedValue([
			tuned({ id: 'any', nozzle_temp_c: 200 }),
			tuned({ id: 'p', printer_id: 'p', nozzle_temp_c: 216 })
		]);
		await open('bambu');
		await button();
		expect(screen.getAllByText('216°C')).toHaveLength(2); // and the first layer
		await fireEvent.change(screen.getByLabelText('Printer'), { target: { value: 'a' } });
		await fireEvent.click(await button());
		expect(got()).toMatchObject({
			compatible_printers: ['Bambu Lab A1 mini 0.4 nozzle'],
			nozzle_temperature: ['200']
		});
	});

	it("starts on the printer's nozzle, and takes another", async () => {
		api.printers.mockResolvedValue([printer('p', 'P3C', 0.6, true)]);
		await open('bambu');
		await button();
		const nozzle = screen.getByLabelText('Nozzle') as HTMLSelectElement;
		expect(nozzle.value).toBe('0.6');
		await fireEvent.change(nozzle, { target: { value: '0.2' } });
		await fireEvent.click(await button());
		expect(got().compatible_printers).toEqual(['Bambu Lab P3C 0.2 nozzle']);
	});

	it('asks for the model of a printer it does not know', async () => {
		api.printers.mockResolvedValue([printer('k', 'Kitchen', 0.4, true)]);
		await open('bambu');
		const model = (await screen.findByLabelText('Model')) as HTMLSelectElement;
		expect(model.value).toBe('');
		expect(screen.queryByRole('button', { name: 'Download .json' })).toBeNull();
		await fireEvent.change(model, { target: { value: 'Bambu Lab X2D' } });
		await fireEvent.click(await button());
		expect(got().compatible_printers).toEqual(['Bambu Lab X2D 0.4 nozzle']);
	});

	it('works with no printers at all', async () => {
		api.printers.mockResolvedValue([]);
		await open('bambu');
		await fireEvent.change(await screen.findByLabelText('Model'), {
			target: { value: 'Bambu Lab P3C' }
		});
		expect(await button()).toBeTruthy();
	});

	it("builds on OrcaSlicer's generic preset for other printers", async () => {
		api.printers.mockResolvedValue([printer('m', 'Prusa MK4', 0.4, true)]);
		await open('orca');
		await fireEvent.click(await button());
		expect(got()).toMatchObject({
			name: 'eSUN PLA+ @Prusa MK4 0.4 nozzle',
			inherits: 'Generic PLA @System'
		});
		expect(got()).not.toHaveProperty('compatible_printers');
	});

	it('does the same for a Bambu Lab printer OrcaSlicer does not have yet', async () => {
		await open('orca');
		await fireEvent.click(await button());
		expect(got()).toMatchObject({ inherits: 'Generic PLA @System' });
	});

	it('says so when the slicer has no preset for it, and offers no download', async () => {
		api.printers.mockResolvedValue([printer('p', 'P3C', 0.2, true)]);
		await open('bambu', { filament: { ...filament, material_code: 'PLA-SILK' } });
		expect(await screen.findByText(/has no preset for PLA-SILK on the/)).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Download .json' })).toBeNull();
	});

	it('says so for a material the slicers do not have', () => {
		render(Section, { filament: { ...filament, material_code: 'WOOD' }, card: '' });
		expect(screen.getByText(/no generic preset for WOOD/)).toBeTruthy();
		expect(screen.queryByRole('button')).toBeNull();
	});

	it("doesn't save the name for someone it's shared with", async () => {
		await open('bambu', { readonly: true });
		await fireEvent.click(await button());
		expect(downloadProfile).toHaveBeenCalled();
		expect(api.saveSlicerProfile).not.toHaveBeenCalled();
	});

	it('can try again when the presets could not be read', async () => {
		loadPresets.mockRejectedValueOnce(new Error('offline'));
		await open('bambu');
		await fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
		expect(await button()).toBeTruthy();
	});
});
