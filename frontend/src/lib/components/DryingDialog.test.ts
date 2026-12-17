// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';
import DryingDialog from './DryingDialog.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

afterEach(() => vi.unstubAllGlobals());

// A dryer of three slots with something drying in slot 1.
const s4 = {
	id: 'd1',
	name: 'Sunlu S4',
	model: null,
	slots: 3,
	notes: null,
	drying: [{ id: 'run', spool_id: 'other', slot: 1 }]
} as unknown as Dryer;

const black = { id: 'black', name: 'Black PLA' };
const teal = { id: 'teal', name: 'Teal PETG' };

function open(
	spools: { id: string; name: string }[],
	answer: (a: Asked) => unknown,
	more: { dryerId?: string; slot?: number } = {}
) {
	const asked = fakeServer((a) => {
		if (a.method === 'GET' && a.path === '/dryers') return [s4];
		return answer(a);
	});
	const onstarted = vi.fn();
	render(DryingDialog, { open: true, spools, onstarted, ...more });
	return { asked, onstarted };
}

const slotFor = (name: string) =>
	screen.getByRole('combobox', { name: `Slot for ${name}` }) as HTMLSelectElement;

describe('DryingDialog', () => {
	it('puts each spool in the next free slot, and sends them', async () => {
		const { asked, onstarted } = open([black, teal], () => []);
		await waitFor(() => expect(slotFor('Teal PETG').value).toBe('3'));
		expect(slotFor('Black PLA').value).toBe('2');
		// Slot 1 is taken.
		const taken = [...slotFor('Black PLA').options].find((o) => o.value === '1')!;
		expect(taken.disabled).toBe(true);

		await fireEvent.click(screen.getByRole('button', { name: 'Start drying' }));
		await waitFor(() => expect(onstarted).toHaveBeenCalled());
		const post = asked.find((a) => a.method === 'POST' && a.path === '/spools/drying')!;
		expect(post.body).toMatchObject({
			dryer_id: 'd1',
			slots: [
				{ spool_id: 'black', slot: 2 },
				{ spool_id: 'teal', slot: 3 }
			]
		});
	});

	it('starts one spool in the slot it was asked for', async () => {
		const { asked, onstarted } = open([black], () => [], { dryerId: 'd1', slot: 3 });
		await waitFor(() => expect(slotFor('Black PLA').value).toBe('3'));

		await fireEvent.click(screen.getByRole('button', { name: 'Start drying' }));
		await waitFor(() => expect(onstarted).toHaveBeenCalled());
		const post = asked.find((a) => a.method === 'POST')!;
		expect(post.body).toMatchObject({ slots: [{ spool_id: 'black', slot: 3 }] });
	});

	it('leaves a slot picked for one spool to it, and says when a free one is left', async () => {
		open([black, teal], () => []);
		await waitFor(() => expect(slotFor('Teal PETG').value).toBe('3'));
		const option = (name: string, value: string) =>
			[...slotFor(name).options].find((o) => o.value === value)!;
		// Slot 3 is Teal's, so Black can't have it; slot 2 is Black's.
		expect(option('Black PLA', '3').disabled).toBe(true);
		expect(option('Black PLA', '3').textContent?.trim()).toBe('Slot 3 (picked)');
		expect(option('Teal PETG', '2').disabled).toBe(true);
		// Left unpicked, each would still get a slot from the server.
		expect(option('Black PLA', '').textContent?.trim()).toBe('Next free slot');

		// With Teal's pick taken back, slot 3 is free for Black again.
		await fireEvent.change(slotFor('Teal PETG'), { target: { value: '' } });
		await waitFor(() => expect(option('Black PLA', '3').disabled).toBe(false));
		expect(option('Teal PETG', '').textContent?.trim()).toBe('Next free slot');
	});

	it("shows the server's words when there aren't slots enough", async () => {
		const third = { id: 'red', name: 'Red PLA' };
		const { asked } = open([black, teal, third], (a) =>
			a.method === 'POST'
				? refusal(400, 'bad_request', 'Sunlu S4 has 2 free slots for 3 spools.')
				: []
		);
		await waitFor(() => expect(slotFor('Teal PETG').value).toBe('3'));
		// Nothing is left for the third.
		expect(slotFor('Red PLA').value).toBe('');
		expect(slotFor('Red PLA').selectedOptions[0].textContent?.trim()).toBe('No free slot');

		await fireEvent.click(screen.getByRole('button', { name: 'Start drying' }));
		expect(await screen.findByRole('alert')).toHaveProperty(
			'textContent',
			'Sunlu S4 has 2 free slots for 3 spools.'
		);
		const post = asked.find((a) => a.method === 'POST')!;
		expect((post.body as { slots: unknown[] }).slots).toEqual([
			{ spool_id: 'black', slot: 2 },
			{ spool_id: 'teal', slot: 3 }
		]);
	});
});
