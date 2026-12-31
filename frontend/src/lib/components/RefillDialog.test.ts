// @vitest-environment jsdom
// "Add spool(s)" and "Add refill(s)" are one dialog, named by what you bought.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import RefillDialog from './RefillDialog.svelte';

// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
};

describe('adding more of a filament', () => {
	it.each([
		[false, 'Add spool(s)', 'Add spool', 'Add 3 spools', 'Adds 3 sealed spools as one entry'],
		[true, 'Add refill(s)', 'Add refill', 'Add 3 refills', 'Adds 3 sealed refills as one entry']
	])('is worded for what you bought (refill: %s)', async (is_refill, title, one, three, says) => {
		render(RefillDialog, {
			open: true,
			spool: makeSpool({ is_refill }),
			onCreated: () => {},
			onMerged: () => {}
		});
		expect(screen.getByText(title)).toBeTruthy();
		expect(screen.getByRole('button', { name: one })).toBeTruthy();
		await fireEvent.input(screen.getByLabelText('How many'), { target: { value: '3' } });
		expect(screen.getByRole('button', { name: three })).toBeTruthy();
		expect(screen.getByText(new RegExp(says))).toBeTruthy();
	});
});
