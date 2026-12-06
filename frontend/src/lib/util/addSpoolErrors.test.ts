import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/client.ts';
import { labelProblem, readProblem, saveProblem } from './addSpoolErrors.ts';

describe('add spool problems', () => {
	it('explains a bad link', () => {
		const p = readProblem(new ApiError(400, 'bad_request', "that doesn't look like a valid URL"));
		expect(p.message).toMatch(/web address/);
	});
	it('explains a private address', () => {
		expect(
			readProblem(new ApiError(400, 'bad_request', 'refusing to fetch a private address')).next
		).toMatch(/public page/);
	});
	it('says a server failure plainly, as one sentence', () => {
		const p = readProblem(new ApiError(500, 'internal', 'Something went wrong on the server.'));
		expect(p.message).toBe("Rollcall couldn't read that page: something went wrong on the server.");
		expect(p.next).toMatch(/Try again/);
	});
	it('passes on why a label could not be read', () => {
		const p = labelProblem(
			new ApiError(
				400,
				'bad_request',
				'Reading labels needs an AI model. An admin can choose one under Settings › AI.'
			)
		);
		expect(p.message).toMatch(/^Reading labels needs an AI model/);
		expect(labelProblem(new ApiError(503, 'unavailable', 'the model said no')).message).toBe(
			'The model said no.'
		);
		expect(labelProblem(new Error('IMG_1.HEIC could not be opened')).next).toMatch(/sharper photo/);
		expect(labelProblem(new ApiError(0, 'network', 'x')).message).toMatch(/didn't answer/);
	});
	it('keeps the form when the server is unreachable', () => {
		expect(saveProblem(new ApiError(0, 'network', 'x')).next).toMatch(/still here/);
	});
	it('names the field the server refused', () => {
		const p = saveProblem(new ApiError(400, 'validation_failed', 'net weight must be above 0'));
		expect(p.message).toBe('Net weight must be above 0');
	});
	it('falls back for anything else', () => {
		expect(saveProblem(new Error('boom')).message).toMatch(/isn’t saved/);
	});
});
