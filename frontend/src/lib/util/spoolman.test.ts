import { describe, expect, it } from 'vitest';
import { moonrakerConfig, spoolmanServer } from './spoolman.ts';

describe('spoolmanServer', () => {
	it('is the origin, the base path and the token', () => {
		expect(spoolmanServer('https://rc.example', '/', 'rcsm_abc')).toBe(
			'https://rc.example/spoolman/rcsm_abc'
		);
		expect(spoolmanServer('http://10.0.0.5:8080', '/rollcall/', 'rcsm_abc')).toBe(
			'http://10.0.0.5:8080/rollcall/spoolman/rcsm_abc'
		);
		expect(spoolmanServer('http://h', '/rollcall', 'rcsm_x')).toBe(
			'http://h/rollcall/spoolman/rcsm_x'
		);
	});
});

describe('moonrakerConfig', () => {
	it("is Moonraker's spoolman section", () => {
		expect(moonrakerConfig('http://h/spoolman/rcsm_x')).toBe(
			'[spoolman]\nserver: http://h/spoolman/rcsm_x\nsync_rate: 5'
		);
	});
});
