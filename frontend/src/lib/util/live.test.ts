import { describe, expect, it } from 'vitest';
import { newClientId, parseChange, wants } from './live.ts';

describe('live updates', () => {
	it('makes ids the server accepts', () => {
		const id = newClientId();
		expect(id).toMatch(/^[0-9a-f]{24}$/);
		expect(newClientId()).not.toBe(id);
	});

	it('reads changes', () => {
		expect(parseChange('{"topic":"spools","client":"a"}')).toEqual({
			topic: 'spools',
			client: 'a'
		});
		expect(parseChange('{"topic":"spools","client":null}')).toEqual({
			topic: 'spools',
			client: null
		});
		expect(parseChange('{"client":"a"}')).toBeNull();
		expect(parseChange('nope')).toBeNull();
	});

	it('skips this tab and other topics', () => {
		const c = { topic: 'spools', client: 'other' };
		expect(wants(null, c, 'me')).toBe(true);
		expect(wants(['spools'], c, 'me')).toBe(true);
		expect(wants(['prints'], c, 'me')).toBe(false);
		expect(wants(null, { ...c, client: 'me' }, 'me')).toBe(false);
		expect(wants(['prints'], { topic: '*', client: null }, 'me')).toBe(true);
	});
});
