import { describe, expect, it } from 'vitest';
import type { Filament, Printer } from '../api/types';
import bambuJson from '../slicer-data/bambu.json';
import orcaJson from '../slicer-data/orca.json';
import { buildProfile, suggestBase } from './slicer';
import {
	bambuMachine,
	findPreset,
	loadPresets,
	machines,
	productProfileName,
	resolveValues,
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

describe('the values shown', () => {
	const preset = findPreset(bambu, 'PLA+', 'Bambu Lab P3C', 0.4)!;
	const shown = (tuned = emptyValues(), from: typeof preset | null = preset) =>
		Object.fromEntries(
			resolveValues(filament, tuned, from).map((v) => [v.label, `${v.value} ${v.from}`])
		);

	it('says where each one is from', () => {
		const v = shown({ ...emptyValues(), nozzle_temp_c: 215 });
		expect(v.Nozzle).toBe('215°C tuned');
		expect(v['Bed (textured and smooth PEI)']).toBe('53°C filament');
		expect(v['Max volumetric speed']).toBe('12 mm³/s slicer');
		expect(v.Fan).toBe('100% slicer');
		expect(v['Retraction length']).toBe('0.4 mm slicer');
		// The preset leaves this one to the printer.
		expect(v).not.toHaveProperty('Retraction speed');
	});
	it('shows a fan that speeds up as a range', () => {
		const abs = findPreset(bambu, 'ABS', 'Bambu Lab P3C', 0.4)!;
		const fan = resolveValues(filament, emptyValues(), abs).find((v) => v.label === 'Fan');
		expect(fan?.value).toBe(
			`${abs.settings.fan_min_speed[0]} to ${abs.settings.fan_max_speed[0]}%`
		);
	});
	it('matches what the profile holds', () => {
		const p = standaloneProfile({ preset, name: 'N @P', filament, tuned: emptyValues() });
		const v = shown();
		expect(v.Nozzle).toBe(`${(p.nozzle_temperature as string[])[0]}°C filament`);
		expect(v['Flow ratio']).toBe(`${(p.filament_flow_ratio as string[])[0]} slicer`);
	});
	it("leaves out what only the slicer knows when there's no preset to read", () => {
		expect(Object.keys(shown(emptyValues(), null))).toEqual([
			'Nozzle',
			'First layer nozzle',
			'Bed (textured and smooth PEI)'
		]);
	});
});

describe("the slicer's printers", () => {
	it('lists each model once', () => {
		expect(machines(bambu)).toContain('Bambu Lab P3C');
		expect(machines(orca)).not.toContain('Bambu Lab P3C');
		expect(new Set(machines(bambu)).size).toBe(machines(bambu).length);
	});
});

describe('the product name', () => {
	it('has the brand, the product, the printer and the nozzle, and no color', () => {
		expect(productProfileName(filament, 'Bambu Lab P3C', 0.4)).toBe(
			'eSUN PLA+ @Bambu Lab P3C 0.4 nozzle'
		);
		expect(productProfileName({ ...filament, product_name: null }, 'MK4', 0.6)).toBe(
			'eSUN PLA+ @MK4 0.6 nozzle'
		);
	});
});

describe("with the brand's own preset", () => {
	const preset = findPreset(bambu, 'PLA+', 'Bambu Lab P3C', 0.4)!;
	const brand = {
		nozzle_temperature: ['225'],
		nozzle_temperature_initial_layer: ['230'],
		textured_plate_temp: ['65'],
		hot_plate_temp: ['60'],
		filament_max_volumetric_speed: ['16', '20'],
		fan_min_speed: ['60'],
		fan_max_speed: ['80']
	};
	const tuned = { ...emptyValues(), nozzle_temp_c: 215 };

	it("puts it after what you tuned and before the filament's own", () => {
		const p = standaloneProfile({ preset, name: 'x @y', filament, tuned, brand });
		expect(p).toMatchObject({
			nozzle_temperature: ['215', '215'],
			nozzle_temperature_initial_layer: ['215', '215'],
			textured_plate_temp: ['65'],
			hot_plate_temp: ['60'],
			filament_max_volumetric_speed: ['16', '20'],
			fan_min_speed: ['60'],
			fan_max_speed: ['80'],
			filament_density: ['1.23']
		});
	});

	it('shows the same values, and that they are from it', () => {
		const shown = Object.fromEntries(
			resolveValues(filament, tuned, preset, brand).map((v) => [v.label, `${v.value} ${v.from}`])
		);
		expect(shown).toMatchObject({
			Nozzle: '215°C tuned',
			'First layer nozzle': '215°C tuned',
			'Bed (textured and smooth PEI)': '65 and 60°C brand',
			'Max volumetric speed': '16 mm³/s brand',
			'Flow ratio': '0.98 slicer',
			Fan: '60 to 80% brand'
		});
	});

	it('goes into a profile that builds on another too', () => {
		const p = buildProfile({ slicer: 'orca', name: 'x', base: 'y', filament, tuned, brand });
		expect(p).toMatchObject({
			nozzle_temperature: ['215'],
			textured_plate_temp: ['65'],
			filament_max_volumetric_speed: Array(6).fill('16')
		});
	});
});
