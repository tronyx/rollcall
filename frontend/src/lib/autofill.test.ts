import { expect, test } from 'vitest';

const files = import.meta.glob<string>('../**/*.svelte', {
	query: '?raw',
	import: 'default',
	eager: true
});

// Browsers fill your sign-in into a password field with autocomplete="off".
test('every password field says which password it is', () => {
	const fields = Object.entries(files).flatMap(([file, source]) =>
		(source.match(/<input\b(?:[^<>]|=>)*?\/>/g) ?? [])
			.filter((tag) => tag.includes('type="password"'))
			.map((tag) => ({ file, tag }))
	);
	expect(fields.length).toBeGreaterThan(10);
	const unclear = fields.filter(
		({ tag }) => !/\{\.\.\.secretField\}|autocomplete=.*(new|current)-password/.test(tag)
	);
	expect(unclear).toEqual([]);
});
