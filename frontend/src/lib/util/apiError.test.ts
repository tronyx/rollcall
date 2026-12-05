import { describe, expect, it } from 'vitest';
import { errorMessage, SERVER_TROUBLE } from './apiError.ts';

describe('errorMessage', () => {
	it('shows what the server wrote for a 4xx', () => {
		expect(errorMessage(400, 'bad_request', 'label code is already in use')).toBe(
			'label code is already in use'
		);
		expect(errorMessage(404, 'not_found', 'spool not found')).toBe('spool not found');
	});

	it('falls back to the status when a 4xx says nothing', () => {
		expect(errorMessage(413, undefined, undefined)).toBe('Request failed (413)');
	});

	it('never shows the raw text of a server failure', () => {
		expect(errorMessage(500, 'internal', 'database is locked')).toBe(SERVER_TROUBLE);
		expect(errorMessage(502, undefined, undefined)).toBe(SERVER_TROUBLE);
		expect(errorMessage(503, undefined, 'upstream connect error')).toBe(SERVER_TROUBLE);
	});

	it('keeps the message Rollcall sends when something it relies on is down', () => {
		expect(errorMessage(503, 'unavailable', "The filament catalog can't be reached.")).toBe(
			"The filament catalog can't be reached."
		);
	});
});
