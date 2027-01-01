import { describe, expect, it } from 'vitest';
import type { Filament, Printer } from '../api/types';
import bambuJson from '../slicer-data/bambu.json';
import orcaJson from '../slicer-data/orca.json';
import { suggestBase } from './slicer';
import {
	bambuMachine,
	findPreset,
	loadPresets,
	standaloneName,
	standaloneProfile,
	type PresetData
} from './slicer-presets';
import { emptyValues } from './tuned';

const bambu = bambuJson as unknown as PresetData;
const orca = orcaJson as unknown as PresetData;
const MATERIALS =
	'PLA PLA+ PLA-SILK PLA-MATTE PLA-CF PETG PETG-CF ABS ASA TPU PA PA-CF PC HIPS PVA'.split(' ');

const filament = {
	brand_name: 'eSUN',
	material_code: 'PLA+',
	product_name: 'PLA+',
	color_name: 'Black',
	color_hex: '#101010',
	diameter_mm: 1.75,
	nozzle_temp_min_c: 210,
	nozzle_temp_max_c: 230,
	bed_temp_min_c: 45,
	bed_temp_max_c: 60,
	density_g_cm3: 1.23
} as unknown as Filament;

describe('which printer it is', () => {
	it("gives the slicer's name for the model", () => {
		expect(bambuMachine('Bambu Lab P3C')).toBe('Bambu Lab P3C');
		expect(bambuMachine('a1 mini')).toBe('Bambu Lab A1 mini');
		expect(bambuMachine('H2D Pro')).toBe('Bambu Lab H2D Pro');
		expect(bambuMachine('X1 Carbon')).toBe('Bambu Lab X1 Carbon');
		expect(bambuMachine('X1C Kitchen')).toBe('Bambu Lab X1 Carbon');
		expect(bambuMachine('Bambu Lab X1')).toBe('Bambu Lab X1');
		expect(bambuMachine('Prusa MK4')).toBeNull();
	});
});

describe('finding the preset', () => {
	it('picks the one for the material, printer and nozzle', () => {
		const find = (code: string, machine: string, nozzle: number) =>
			findPreset(bambu, code, machine, nozzle)?.name;
		expect(find('PLA+', 'Bambu Lab P3C', 0.4)).toBe('Generic PLA @BBL P3C');
		expect(find('PLA', 'Bambu Lab X2D', 0.4)).toBe('Generic PLA @BBL X2D 0.4 nozzle');
		expect(find('PLA', 'Bambu Lab X2D', 0.35)).toBe('Generic PLA @BBL X2D 0.4 nozzle');
		expect(find('pla', 'Bambu Lab X2D', 0.6)).toBe('Generic PLA @BBL X2D');
		expect(find('PLA-SILK', 'Bambu Lab P3C', 0.2)).toBeUndefined();
		expect(find('ABS', 'Bambu Lab A1 mini', 0.4)).toBeUndefined();
		expect(find('WOOD', 'Bambu Lab P3C', 0.4)).toBeUndefined();
	});
	it('has none for the P3C in OrcaSlicer, which has no P3C', () => {
		expect(findPreset(orca, 'PLA', 'Bambu Lab P3C', 0.4)).toBeNull();
		expect(findPreset(orca, 'PLA', 'Bambu Lab X2D', 0.4)).not.toBeNull();
	});
	it('agrees with the preset Rollcall suggests to build on', () => {
		const machines = [...new Set(bambu.presets.flatMap((p) => p[1]))].map((m) =>
			m.replace(/ \d\.\d nozzle$/, '')
		);
		for (const machine of new Set(machines))
			for (const code of MATERIALS)
				for (const nozzle of [0.2, 0.4, 0.6, 0.8]) {
					const printer = { name: machine, model: null } as Printer;
					const found = findPreset(bambu, code, bambuMachine(machine)!, nozzle)?.name ?? '';
					expect(`${machine} ${nozzle}: ${found}`).toBe(
						`${machine} ${nozzle}: ${suggestBase('bambu', code, printer, nozzle)}`
					);
				}
	});
	it('loads the data of each slicer', async () => {
		expect((await loadPresets('bambu')).version).toBe(bambu.version);
		expect((await loadPresets('orca')).version).toBe(orca.version);
	});
});

describe('the stand-alone profile', () => {
	const p3c = findPreset(bambu, 'PLA+', 'Bambu Lab P3C', 0.4)!;
	const x2d = findPreset(orca, 'PLA+', 'Bambu Lab X2D', 0.4)!;
	const make = (preset = p3c, tuned = emptyValues(), f = filament) =>
		standaloneProfile({
			preset,
			name: 'eSUN PLA+ @P3C',
			filament: f,
			tuned,
			notes: 'Hi'
		});

	it('has what the AMS list needs: no parent, an id, and its printer', () => {
		const p = make();
		expect(p.inherits).toBe('');
		expect(p.from).toBe('User');
		expect(p.filament_id).toMatch(/^P[0-9a-f]{7}$/);
		expect(p.compatible_printers).toEqual(['Bambu Lab P3C 0.4 nozzle']);
		expect(p.filament_settings_id).toEqual(['eSUN PLA+ @P3C']);
		expect(p.filament_vendor).toEqual(['eSUN']);
		expect(p.version).toBe('2.9.2.0');
		expect(p).not.toHaveProperty('setting_id');
	});
	it('keeps one id per filament, whatever the printer', () => {
		const id = (name: string) =>
			standaloneProfile({ preset: p3c, name, filament, tuned: emptyValues() }).filament_id;
		expect(id('eSUN PLA+ @P3C')).toBe(id('eSUN PLA+ @X2D 0.4 nozzle'));
		expect(id('eSUN PLA+ @P3C')).not.toBe(id('eSUN PLA @P3C'));
		expect(id('Füllstoff „Weiß“ 白 @P3C')).toMatch(/^P[0-9a-f]{7}$/);
	});
	it("fills in the filament's values, and the slicer's for the rest", () => {
		const p = make();
		expect(p.nozzle_temperature).toEqual(['220', '220']);
		expect(p.nozzle_temperature_range_low).toEqual(['210']);
		expect(p.textured_plate_temp).toEqual(['53']);
		expect(p.filament_density).toEqual(['1.23']);
		expect(p.filament_max_volumetric_speed).toEqual(p3c.settings.filament_max_volumetric_speed);
		expect(p.filament_start_gcode).toEqual(p3c.settings.filament_start_gcode);
		expect(p.filament_notes).toBe('Hi');
	});
	it('puts tuned values first, for every extruder type', () => {
		const tuned = {
			...emptyValues(),
			nozzle_temp_c: 215,
			max_volumetric_speed_mm3_s: 14.5,
			pressure_advance: 0.025,
			fan_speed_pct: 80
		};
		const b = make(p3c, tuned);
		expect(b.nozzle_temperature).toEqual(['215', '215']);
		expect(b.nozzle_temperature_initial_layer).toEqual(['215', '215']);
		expect(b.filament_max_volumetric_speed).toEqual(['14.5', '14.5']);
		expect(b.pressure_advance).toEqual(['0.025']);
		const variants = (x2d.settings.filament_extruder_variant as string[]).length;
		const o = make(x2d, tuned);
		// OrcaSlicer keeps these per extruder type too.
		expect(o.pressure_advance).toHaveLength(variants);
		expect(o.fan_max_speed).toEqual(Array(variants).fill('80'));
		expect(o.filament_notes).toEqual(['Hi']);
	});
	it("uses the slicer's values for a filament without any", () => {
		const bare = {
			...filament,
			nozzle_temp_min_c: null,
			nozzle_temp_max_c: null,
			bed_temp_min_c: null,
			bed_temp_max_c: null,
			density_g_cm3: null
		} as Filament;
		const p = make(p3c, emptyValues(), bare);
		for (const key of ['nozzle_temperature', 'hot_plate_temp', 'filament_density'])
			expect(p[key]).toEqual(p3c.settings[key]);
	});
	it('gives every setting a full list, for every preset there is', () => {
		for (const data of [bambu, orca])
			for (const [name, machines] of data.presets) {
				const code = MATERIALS.find(
					(m) =>
						findPreset(data, m, machines[0].slice(0, -11), Number(machines[0].slice(-10, -7)))
							?.name === name
				);
				expect(code, name).toBeDefined();
				const preset = findPreset(
					data,
					code!,
					machines[0].slice(0, -11),
					Number(machines[0].slice(-10, -7))
				)!;
				const n = preset.settings.filament_extruder_variant.length;
				const p = make(preset);
				for (const key of data.perVariant)
					if (key in p) expect(p[key], `${name} ${key}`).toHaveLength(n);
			}
	});
});

describe('its name', () => {
	it('always has a printer after an @, which the AMS list needs', () => {
		const printer = 'Bambu Lab P3C 0.4 nozzle';
		expect(standaloneName('eSUN PLA+ @P3C (Rollcall)', printer)).toBe('eSUN PLA+ @P3C (Rollcall)');
		expect(standaloneName(' My PLA ', printer)).toBe('My PLA @Bambu Lab P3C 0.4 nozzle');
		expect(standaloneName('@home', printer)).toBe('home @Bambu Lab P3C 0.4 nozzle');
	});
});
