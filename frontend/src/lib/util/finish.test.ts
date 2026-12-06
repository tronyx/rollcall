import { describe, expect, it } from 'vitest';
import { finishLabel, guessFinish, guessMultiColor, materialCode } from './finish.ts';

describe('guessFinish', () => {
	// The same cases as the server's own test (backend/src/models/filament.rs).
	it('reads the finish from the product line and color', () => {
		expect(guessFinish('PLA', ['PLA Silk', 'Gold'])).toBe('silk');
		expect(guessFinish('PLA', ['PolyTerra', 'Matte Black'])).toBe('matte');
		expect(guessFinish('PLA', ['PLA Galaxy', 'Purple'])).toBe('sparkle');
		expect(guessFinish('PLA', [null, 'Glitter Green'])).toBe('sparkle');
		expect(guessFinish('PLA', [null, 'Glow in the Dark Blue'])).toBe('glow');
		expect(guessFinish('PLA', ['PLA Marble', 'White'])).toBe('marble');
		expect(guessFinish('PLA', ['Wood PLA', 'Walnut'])).toBe('wood');
		expect(guessFinish('PETG', [undefined, 'Clear'])).toBe('translucent');
		expect(guessFinish('PETG', [null, 'Transparent Red'])).toBe('translucent');
		expect(guessFinish('PLA', ['PLA Glossy', 'Red'])).toBe('glossy');
		expect(guessFinish('PLA', ['PLA Carbon Fiber', 'Black'])).toBe('carbon');
	});

	it('reads it from the material code when the names say nothing', () => {
		expect(guessFinish('PLA-SILK', [null, 'Gold'])).toBe('silk');
		expect(guessFinish('pla-matte', ['', 'Black'])).toBe('matte');
		expect(guessFinish('PLA-WOOD', [null, 'Oak'])).toBe('wood');
		expect(guessFinish('PETG-CF', [null, 'Black'])).toBe('carbon');
		expect(guessFinish('PA6-CF20', [null, 'Black'])).toBe('carbon');
	});

	it('lets the most telling word win, and whole words only', () => {
		expect(guessFinish('PLA', ['Silk Rainbow', 'Glow Mix'])).toBe('glow');
		expect(guessFinish('PLA', ['Matte', 'Clear'])).toBe('matte');
		// "Redwood" isn't wood, and "Mattel" isn't matte.
		expect(guessFinish('PLA', [null, 'Redwood Brown'])).toBeNull();
		expect(guessFinish('PLA', ['Mattel Edition', 'Pink'])).toBeNull();
	});

	it('is null when nothing says', () => {
		expect(guessFinish('PLA', ['PLA Basic', 'Jade White'])).toBeNull();
		expect(guessFinish(null, [])).toBeNull();
	});
});

describe('guessMultiColor', () => {
	it('tells a rainbow from a dual color', () => {
		expect(guessMultiColor(['PLA Rainbow', 'Candy'])).toBe('gradient');
		expect(guessMultiColor([null, 'Gradient Sunset'])).toBe('gradient');
		expect(guessMultiColor(['Multicolor', null])).toBe('gradient');
		expect(guessMultiColor(['Silk Dual Color', 'Red-Blue'])).toBe('coextruded');
		expect(guessMultiColor([null, 'Tri-color Gold Silver Copper'])).toBe('coextruded');
		expect(guessMultiColor(['Co-extruded', 'Black Gold'])).toBe('coextruded');
		expect(guessMultiColor(['PLA Basic', 'Bicycle Red'])).toBeNull();
	});
});

describe('materialCode', () => {
	it('writes a code the way the server stores it', () => {
		expect(materialCode(' petg cf ')).toBe('PETG-CF');
		expect(materialCode('pla_wood')).toBe('PLA-WOOD');
		expect(materialCode('PC/ABS')).toBe('PC-ABS');
		expect(materialCode('pla+')).toBe('PLA+');
		expect(materialCode('PA6--CF-')).toBe('PA6-CF');
	});

	it('refuses what cannot be a code', () => {
		expect(materialCode('')).toBeNull();
		expect(materialCode('+PLA')).toBeNull();
		expect(materialCode('PLA (wood)')).toBeNull();
		expect(materialCode('Polylactic acid with wood fibers')).toBeNull();
	});
});

describe('finishLabel', () => {
	it('names a finish, and is empty without one', () => {
		expect(finishLabel('carbon')).toBe('Carbon fiber');
		expect(finishLabel(null)).toBe('');
	});
});
