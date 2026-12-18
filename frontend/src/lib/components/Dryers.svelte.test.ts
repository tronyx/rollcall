// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import Dryers from './Dryers.svelte';

const dryer = {
	id: 'd1',
	name: 'Dry',
	model: 'Sunlu S1 Plus',
	slots: 1,
	drying: []
} as unknown as Dryer;

describe('Dryers selection', () => {
	it('clears when you click off the cards in the Dryers box', async () => {
		const page = document.createElement('div');
		const box = document.createElement('section');
		page.append(box);
		document.body.append(page);
		const props = $state({ dryers: [dryer], selected: 'd1', spools: [] });
		const { container } = render(Dryers, { target: box, props });
		const card = container.querySelector('ul > li') as HTMLElement;
		const panel = screen.getByRole('heading', { name: /What's drying/ });

		// A click on the card itself, in the slots panel, or outside the box keeps it.
		await fireEvent.click(card.querySelector('div') as HTMLElement);
		await fireEvent.click(panel);
		await fireEvent.click(page);
		expect(props.selected).toBe('d1');

		// A click on the empty space beside the cards clears it.
		await fireEvent.click(container.querySelector('ul') as HTMLElement);
		expect(props.selected).toBe('');
		page.remove();
	});
});
