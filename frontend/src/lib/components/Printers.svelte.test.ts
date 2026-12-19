// @vitest-environment jsdom
import { fireEvent, render } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Printer } from '#lib/api/types.ts';
import Printers from './Printers.svelte';

const printer = {
	id: 'p1',
	name: 'X1C',
	model: 'Bambu Lab P2S',
	nozzle_diameter_mm: 0.4
} as Printer;

describe('Printers selection', () => {
	it('clears when you click off the cards in the Printers box', async () => {
		const page = document.createElement('div');
		const box = document.createElement('section');
		page.append(box);
		document.body.append(page);
		const props = $state({ printers: [printer], selected: 'p1' });
		const { container } = render(Printers, { target: box, props });
		const card = [...container.querySelectorAll('ul > li')].at(-1) as HTMLElement;

		// A click on the card itself or outside the box keeps it.
		await fireEvent.pointerDown(card);
		await fireEvent.click(card);
		await fireEvent.pointerDown(page);
		await fireEvent.click(page);
		expect(props.selected).toBe('p1');

		// A press on a card that ends as a click beside them keeps it too.
		await fireEvent.pointerDown(card);
		await fireEvent.click(box);
		expect(props.selected).toBe('p1');

		// A click on the empty space beside the cards clears it.
		await fireEvent.pointerDown(box);
		await fireEvent.click(box);
		expect(props.selected).toBe('');
		page.remove();
	});

	it('leaves the no-printer filter alone', async () => {
		const box = document.createElement('section');
		document.body.append(box);
		const props = $state({ printers: [printer], selected: 'none' });
		render(Printers, { target: box, props });
		await fireEvent.pointerDown(box);
		await fireEvent.click(box);
		expect(props.selected).toBe('none');
		box.remove();
	});
});
