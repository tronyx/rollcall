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

	it('wraps a long title with no spaces instead of widening the page', () => {
		render(PageTitle, { eyebrow: 'Model', title: 'Benchy_v2_final_0.2mm.3mf' });
		expect(screen.getByRole('heading', { level: 1 }).className).toMatch(
			/break-words|overflow-wrap/
		);
	});
});
