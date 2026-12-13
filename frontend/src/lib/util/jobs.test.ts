import { describe, expect, it } from 'vitest';
import { isRunning, jobLine, jobPercent, jobProblem, jobTitle, scanSummary } from './jobs.ts';

const job = (over: Record<string, unknown> = {}) => ({
	kind: 'library_scan',
	state: 'running' as const,
	done: 0,
	total: 0,
	message: null as string | null,
	error: null as string | null,
	...over
});

describe('background jobs', () => {
	it('knows a running job from one that ended', () => {
		expect(isRunning(job())).toBe(true);
		expect(isRunning(job({ state: 'done' }))).toBe(false);
		expect(isRunning(job({ state: 'interrupted' }))).toBe(false);
		expect(isRunning(null)).toBe(false);
	});

	it('gives a percentage only once there is something to count', () => {
		expect(jobPercent(job())).toBeNull();
		expect(jobPercent(job({ done: 1, total: 4 }))).toBe(25);
		expect(jobPercent(job({ done: 2, total: 3 }))).toBe(67);
		expect(jobPercent(job({ done: 9, total: 4 }))).toBe(100);
		expect(jobPercent(job({ done: -1, total: 4 }))).toBe(0);
		// A finished job is whole, whatever its last count said.
		expect(jobPercent(job({ state: 'done', done: 0, total: 0 }))).toBe(100);
		expect(jobPercent(job({ state: 'failed', done: 1, total: 2 }))).toBe(50);
	});

	it('says what a job is doing', () => {
		expect(jobLine(job())).toBe('Scanning the library folder…');
		expect(jobLine(job({ message: 'Reading Benchy', done: 3, total: 12 }))).toBe(
			'Reading Benchy… 25%'
		);
		expect(jobLine(job({ kind: 'backup', message: '  ' }))).toBe('Backing up…');
		expect(jobTitle('backup_check')).toBe('Checking the backup');
		expect(jobTitle('something new')).toBe('Working');
	});

	it('says why a job did not finish', () => {
		expect(jobProblem(job())).toBeNull();
		expect(jobProblem(job({ state: 'done' }))).toBeNull();
		expect(jobProblem(job({ state: 'failed', error: 'the disk is full' }))).toBe(
			'the disk is full'
		);
		expect(jobProblem(job({ state: 'failed' }))).toMatch(/server log/);
		expect(jobProblem(job({ state: 'cancelled', error: 'Cancelled.' }))).toBe('Cancelled.');
		expect(jobProblem(job({ state: 'interrupted' }))).toMatch(/Start it again/);
	});

	it('sums up a library scan', () => {
		expect(
			scanSummary({
				models_added: 1,
				files_added: 3,
				files_removed: 0,
				files_moved: 0,
				problems: []
			})
		).toBe('Found 1 new model and 3 new files.');
		expect(
			scanSummary({
				models_added: 0,
				files_added: 1,
				files_removed: 1,
				files_moved: 0,
				problems: []
			})
		).toBe('Found 0 new models and 1 new file; 1 file is gone from the folder.');
		expect(
			scanSummary({
				models_added: 2,
				files_added: 0,
				files_removed: 4,
				files_moved: 0,
				problems: []
			})
		).toBe('Found 2 new models and 0 new files; 4 files are gone from the folder.');
		expect(
			scanSummary({
				models_added: 0,
				files_added: 0,
				files_removed: 0,
				files_moved: 1,
				problems: []
			})
		).toBe('Found 0 new models and 0 new files; 1 file was moved or renamed and kept its place.');
		expect(
			scanSummary({
				models_added: 0,
				files_added: 1,
				files_removed: 2,
				files_moved: 5,
				problems: []
			})
		).toBe(
			'Found 0 new models and 1 new file; 5 files were moved or renamed and kept their place; 2 files are gone from the folder.'
		);
	});
});
