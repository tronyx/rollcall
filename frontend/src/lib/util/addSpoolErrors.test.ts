import { describe, expect, it } from 'vitest';
import { ApiError } from '../api/client.ts';
import { readProblem, saveProblem } from './addSpoolErrors.ts';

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
