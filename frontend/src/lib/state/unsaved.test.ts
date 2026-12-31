import { afterEach, describe, expect, it } from 'vitest';
import { changed, okToLeave, pending, question, watch } from './unsaved.svelte.ts';

describe('unsaved changes', () => {
	const stop: (() => void)[] = [];
	afterEach(() => stop.splice(0).forEach((s) => s()));

	it('lists the forms with changes, while they are on the page', () => {
		let spool = false;
		stop.push(watch(() => spool, 'the spool'));
		const printer = watch(() => true, 'the printer');
		expect(pending()).toEqual(['the printer']);
		spool = true;
		expect(pending()).toEqual(['the spool', 'the printer']);
		printer();
		expect(pending()).toEqual(['the spool']);
	});

	it('asks in words that name what would be lost', () => {
		expect(question([])).toBeNull();
		expect(question(['the spool'])).toBe('Leave without saving your changes to the spool?');
		expect(question(['the spool', 'the printer'])).toBe(
			'Leave without saving your changes to the spool and the printer?'
		);
		expect(question(['a', 'b', 'c'])).toBe('Leave without saving your changes to a, b and c?');
	});

	it('lets you leave when nothing is unsaved, and asks otherwise', () => {
		let asked = '';
		const ask = (q: string) => ((asked = q), false);
		expect(okToLeave(ask)).toBe(true);
		expect(asked).toBe('');
		stop.push(watch(() => true, 'the order'));
		expect(okToLeave(ask)).toBe(false);
		expect(asked).toBe('Leave without saving your changes to the order?');
		expect(okToLeave(() => true)).toBe(true);
	});

	it('asks with a warning for what is shown only once', () => {
		let asked = '';
		const ask = (q: string) => ((asked = q), false);
		stop.push(watch(() => true, 'the pairing code', "The pairing code won't be shown again."));
		// It counts as something to lose when the tab is closed.
		expect(pending()).toEqual(['the pairing code']);
		expect(okToLeave(ask)).toBe(false);
		expect(asked).toBe("The pairing code won't be shown again. Leave this page?");
		stop.push(watch(() => true, 'the order'));
		expect(okToLeave(ask)).toBe(false);
		expect(asked).toBe(
			"The pairing code won't be shown again. Leave without saving your changes to the order?"
		);
	});

	it('compares a form with what was saved, whatever the order of its keys', () => {
		expect(changed({ a: 1, b: 'x' }, { b: 'x', a: 1 })).toBe(false);
		expect(changed({ a: 1, b: 'x' }, { a: 1, b: 'y' })).toBe(true);
		expect(changed({ list: [1, 2] }, { list: [1, 2] })).toBe(false);
		expect(changed({ list: [1, 2] }, { list: [2, 1] })).toBe(true);
		// Nothing saved to compare with yet: nothing to lose.
		expect(changed({ a: 1 }, null)).toBe(false);
		// An empty text box and a missing value are the same.
		expect(changed({ a: '' }, { a: null })).toBe(false);
	});
});
