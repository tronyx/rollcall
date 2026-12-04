import { describe, expect, it } from 'vitest';
import type { ModelFile } from '#lib/api/types.ts';
import {
	fileSize,
	formatOf,
	parseTags,
	pickRandom,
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
	url: `/api/model-files/${id}/file`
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
});
