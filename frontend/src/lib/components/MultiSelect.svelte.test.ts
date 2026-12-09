// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import MultiSelect from './MultiSelect.svelte';

const choices = [
	{ value: 'b1', label: 'Bambu Lab' },
	{ value: 'b2', label: 'Elegoo' },
	{ value: 'b3', label: 'Sunlu' }
];

function open(value?: string) {
	const props = $state({ value, choices, label: 'Brand', all: 'All brands', plural: 'brands' });
	render(MultiSelect, props);
	return props;
}

describe('MultiSelect', () => {
	it('picks several and names them', async () => {
		const props = open();
		const button = screen.getByRole('button', { name: 'Brand: All brands' });
		await fireEvent.click(button);
		await fireEvent.click(screen.getByLabelText('Elegoo'));
		await fireEvent.click(screen.getByLabelText('Bambu Lab'));
		// In the list's order, whatever order they were ticked in.
		expect(props.value).toBe('b1,b2');
		expect(screen.getByRole('button', { name: 'Brand: Bambu Lab, Elegoo' })).toBeTruthy();
		await fireEvent.click(screen.getByLabelText('Sunlu'));
		expect(screen.getByRole('button', { name: 'Brand: 3 brands' })).toBeTruthy();
	});

	it('unticking the last one, or the clear button, picks every one again', async () => {
		const props = open('b2');
		await fireEvent.click(screen.getByRole('button', { name: 'Brand: Elegoo' }));
		await fireEvent.click(screen.getByLabelText('Elegoo'));
		expect(props.value).toBeUndefined();
		await fireEvent.click(screen.getByLabelText('Sunlu'));
		await fireEvent.click(screen.getByRole('button', { name: 'All brands' }));
		expect(props.value).toBeUndefined();
	});
});
