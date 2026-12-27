import { describe, expect, it } from 'vitest';
import { HOSTED_LOCAL_OFF, HOSTED_ONLY, HOSTED_PRINTERS } from './hosted.ts';

describe('what a hosted Rollcall says', () => {
	it("is the server's own words", () => {
		expect(HOSTED_ONLY).toBe(
			'This Rollcall is hosted, so it connects only to internet addresses, not to local network ones.'
		);
		expect(HOSTED_LOCAL_OFF).toBe(
			'This Rollcall is hosted, so local network addresses are always off.'
		);
		expect(HOSTED_PRINTERS).toBe(
			"On a hosted Rollcall, printers connect through a Rollcall helper on your own network. Choose the helper in the printer's connection."
		);
	});
});
