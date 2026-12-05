import { describe, expect, it } from 'vitest';
import { webLink } from './links.ts';

describe('webLink', () => {
	it('gives the link and its site for http and https', () => {
		expect(webLink('https://us.store.bambulab.com/products/petg-hf')).toEqual({
			href: 'https://us.store.bambulab.com/products/petg-hf',
			host: 'us.store.bambulab.com'
		});
		expect(webLink(' http://example.com ')?.host).toBe('example.com');
	});

	it('refuses anything that is not a web address', () => {
		expect(webLink('javascript:alert(1)')).toBeNull();
		expect(webLink('data:text/html,<script>alert(1)</script>')).toBeNull();
		expect(webLink('file:///etc/passwd')).toBeNull();
	});

	it('does not throw on a value that does not parse', () => {
		expect(webLink('not a link')).toBeNull();
		expect(webLink('example.com/filament')).toBeNull();
		expect(webLink('')).toBeNull();
		expect(webLink(null)).toBeNull();
	});
});
