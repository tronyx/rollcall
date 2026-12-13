import { describe, expect, it } from 'vitest';
import type { ModelFile } from '#lib/api/types.ts';
import {
	fileSize,
	formatOf,
	parseTags,
	pickRandom,
	printSetupLine,
	plateLine,
	platePicture,
	unslicedLine,
	slicerLink,
	previewFile,
	refused,
	uploadGroups
} from './models.ts';

const file = (format: string, size: number, id = format): ModelFile => ({
	id,
	model_id: 'm',
	source: 'upload',
	original_name: `${id}.${format}`,
	format,
	size_bytes: size,
	sha256: '',
	created_at: '',
	url: `/api/model-files/${id}/file`,
	plates: [],
	print_printer: null,
	print_nozzle_mm: null,
	print_layer_mm: null,
	print_bed_type: null
});

describe('model library helpers', () => {
	it('reads sizes', () => {
		expect(fileSize(512)).toBe('512 B');
		expect(fileSize(1536)).toBe('1.5 KB');
		expect(fileSize(25 * 1024 * 1024)).toBe('25 MB');
		expect(fileSize(3.4 * 1024 ** 3)).toBe('3.4 GB');
	});

	it('cleans tags', () => {
		expect(parseTags('Desk, desk,  cable   management ,#Toys,,')).toEqual([
			'desk',
			'cable management',
			'toys'
		]);
	});

	it('knows formats', () => {
		expect(formatOf('Benchy.STL')).toBe('stl');
		expect(formatOf('a.step')).toBe('step');
		expect(formatOf('a.zip')).toBeNull();
		const f = (name: string) => new File(['x'], name);
		expect(refused([f('a.stl'), f('b.txt'), f('c.zip')])).toEqual(['b.txt']);
	});

	it('picks the file to show', () => {
		expect(
			previewFile([file('3mf', 10), file('stl', 500, 'big'), file('stl', 5, 'small')])?.id
		).toBe('small');
		expect(previewFile([file('step', 1), file('3mf', 2)])?.format).toBe('3mf');
		expect(previewFile([file('step', 1)])).toBeNull();
	});

	it('groups uploads', () => {
		const f = (name: string) => new File(['x'], name);
		const a = f('a.stl');
		const b = f('b.stl');
		const z = f('pack.zip');
		expect(uploadGroups([a, b, z], true)).toEqual([[a, b], [z]]);
		expect(uploadGroups([a, b, z], false)).toEqual([[a], [b], [z]]);
		expect(uploadGroups([z], false)).toEqual([[z]]);
	});

	it('picks at random', () => {
		expect(pickRandom([], () => 0.5)).toBeNull();
		expect(pickRandom(['a', 'b', 'c'], () => 0.99)).toBe('c');
		expect(pickRandom(['a', 'b', 'c'], () => 0)).toBe('a');
	});

	it('describes plates and slicer links', () => {
		const plate = {
			plate: 2,
			sliced: true,
			grams: 13.5,
			seconds: 4800,
			picture: false,
			filaments: [
				{ filament_type: 'PETG', color_hex: null, grams: 10 },
				{ filament_type: 'PLA', color_hex: null, grams: 3.5 },
				{ filament_type: 'PETG', color_hex: null, grams: 0 }
			]
		};
		expect(plateLine(plate, 2)).toBe('Plate 2: 13.5 g · 1 h 20 min · PETG, PLA');
		expect(plateLine({ ...plate, seconds: null, filaments: [] }, 1)).toBe('13.5 g');
		expect(platePicture('f1', { ...plate, picture: true })).toBe(
			'/api/model-files/f1/plates/2/picture'
		);
		expect(platePicture('f1', { ...plate, picture: false })).toBeNull();
		const project = { ...plate, sliced: false, grams: 0, seconds: null };
		expect(unslicedLine([project, { ...project, plate: 3 }])).toBe(
			'Not sliced · 2 plates · PETG, PLA'
		);
		expect(unslicedLine([{ ...project, filaments: [] }])).toBe('Not sliced');
		expect(slicerLink('bambustudio', 'http://rc.lan/api/open/abc/Benchy.3mf')).toBe(
			'bambustudio://open?file=http%3A%2F%2Frc.lan%2Fapi%2Fopen%2Fabc%2FBenchy.3mf'
		);
	});

	it('says what a 3MF was set up to print on', () => {
		const f = file('3mf', 1);
		expect(printSetupLine(f)).toBeNull();
		expect(
			printSetupLine({
				...f,
				print_printer: 'Bambu Lab A1',
				print_nozzle_mm: '0.4',
				print_layer_mm: '0.16',
				print_bed_type: 'Textured PEI Plate'
			})
		).toBe('For Bambu Lab A1 · 0.4 mm nozzle · 0.16 mm layers · Textured PEI Plate');
		expect(printSetupLine({ ...f, print_nozzle_mm: '0.6' })).toBe('0.6 mm nozzle');
	});
});
