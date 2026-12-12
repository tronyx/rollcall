// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import PageTitle from './PageTitle.svelte';

describe('PageTitle', () => {
	it('puts the small label above the page heading', () => {
		const { container } = render(PageTitle, { eyebrow: 'History', title: 'Prints' });
		const heading = screen.getByRole('heading', { level: 1, name: 'Prints' });
		const label = container.querySelector('.eyebrow');
		expect(label?.textContent).toBe('History');
		expect(label?.compareDocumentPosition(heading)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
	});
});
