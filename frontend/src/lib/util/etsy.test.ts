import { describe, expect, it } from 'vitest';
import { etsyCallbackUrl, syncSummary } from './etsy.ts';

describe('etsyCallbackUrl', () => {
	it('is the Etsy page, under a sub-path too', () => {
		expect(etsyCallbackUrl('https://rollcall.example.com', '/etsy')).toBe(
			'https://rollcall.example.com/etsy'
		);
		expect(etsyCallbackUrl('https://example.com/', '/rollcall/etsy')).toBe(
			'https://example.com/rollcall/etsy'
		);
	});
});

describe('syncSummary', () => {
	it('says what changed', () => {
		expect(syncSummary(0, 0)).toBe('Nothing new');
		expect(syncSummary(1, 0)).toBe('1 new order');
		expect(syncSummary(3, 1)).toBe('3 new orders, 1 order moved on');
		expect(syncSummary(0, 2)).toBe('2 orders moved on');
	});
});
