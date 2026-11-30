import { describe, expect, it } from 'vitest';
import { typing } from './shortcuts.ts';

const press = (target: unknown, mods: Partial<KeyboardEvent> = {}) =>
	({ target, ctrlKey: false, metaKey: false, altKey: false, ...mods }) as unknown as KeyboardEvent;
const el = (inField: boolean) => ({ closest: () => (inField ? {} : null) });

describe('shortcuts', () => {
	it('stay out of the way while typing or with a modifier', () => {
		expect(typing(press(el(true)))).toBe(true);
		expect(typing(press(el(false), { ctrlKey: true }))).toBe(true);
		expect(typing(press(el(false)))).toBe(false);
		expect(typing(press(null))).toBe(false);
	});
});
