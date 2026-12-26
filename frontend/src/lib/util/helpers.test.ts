import { describe, expect, it } from 'vitest';
import { codeClock, helperAddress, onlyThisComputer } from './helpers.ts';

describe('the address a helper is given', () => {
	it('is the page’s origin, with the base path Rollcall is served under', () => {
		expect(helperAddress('https://rollcall.example.com', '')).toBe('https://rollcall.example.com');
		expect(helperAddress('https://example.com', '/rollcall')).toBe('https://example.com/rollcall');
		expect(helperAddress('http://192.168.1.5:8080', '/')).toBe('http://192.168.1.5:8080');
	});

	it('knows an address that only works on this computer', () => {
		for (const h of ['localhost', 'LOCALHOST', '127.0.0.1', '[::1]'])
			expect(onlyThisComputer(h), h).toBe(true);
		for (const h of ['rollcall.example.com', '192.168.1.5', 'localhost.example.com'])
			expect(onlyThisComputer(h), h).toBe(false);
	});
});

describe('the time a pairing code has left', () => {
	it('counts in minutes and seconds, and stops at none', () => {
		expect(codeClock(600)).toBe('10:00');
		expect(codeClock(59.2)).toBe('1:00');
		expect(codeClock(5)).toBe('0:05');
		expect(codeClock(-3)).toBe('0:00');
	});
});
