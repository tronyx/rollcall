// @vitest-environment jsdom
// Adding or changing a printer or a dryer happens in a pop-up, with the cards
// left as they were. It asks before closing over changes not saved.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Dryers from './Dryers.svelte';
import Printers from './Printers.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

afterEach(() => vi.unstubAllGlobals());

const printer = {
	id: 'p1',
	name: 'X1C',
	model: 'Bambu Lab X1C',
	nozzle_diameter_mm: 0.4,
	is_default: false,
	hardened_nozzle: false
};
const dryer = { id: 'd1', name: 'Dry', model: 'Sunlu S1 Plus', slots: 1, drying: [] };

const machines = [
	{
		kind: 'printer',
		path: '/printers',
		one: printer,
		show: () => render(Printers, { printers: [printer] as never })
	},
	{
		kind: 'dryer',
		path: '/dryers',
		one: dryer,
		show: () => render(Dryers, { dryers: [dryer] as never, spools: [] })
	}
];

describe.each(machines)('the $kind form', ({ kind, path, one, show }) => {
	const edit = () => screen.getByRole('button', { name: `Edit ${one.name}` });
	const name = (box: HTMLElement) => within(box).getByLabelText(/^Name/) as HTMLInputElement;

	it('opens over the cards to change one, and leaves them in place', async () => {
		show();
		await userEvent.click(edit());
		const box = screen.getByRole('dialog', { name: `Edit ${one.name}` });
		expect(name(box).value).toBe(one.name);
		// The card is still there, outside the pop-up.
		expect(box.contains(edit())).toBe(false);
	});

	it('opens empty to add one, in Name', async () => {
		show();
		await userEvent.click(screen.getByRole('button', { name: `+ Add ${kind}` }));
		const box = screen.getByRole('dialog', { name: `New ${kind}` });
		expect(name(box).value).toBe('');
		await waitFor(() => expect(document.activeElement).toBe(name(box)));
	});

	it('closes at once with nothing changed, and asks when something is', async () => {
		const ask = vi.fn(() => false);
		vi.stubGlobal('confirm', ask);
		show();
		await userEvent.click(edit());
		await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
		expect(screen.queryByRole('dialog')).toBeNull();
		expect(ask).not.toHaveBeenCalled();

		await userEvent.click(edit());
		await userEvent.type(name(screen.getByRole('dialog')), ' 2');
		await userEvent.click(screen.getByRole('button', { name: 'Close' }));
		await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
		expect(ask).toHaveBeenCalledTimes(2);
		expect(name(screen.getByRole('dialog')).value).toBe(`${one.name} 2`);

		ask.mockReturnValue(true);
		await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
		expect(screen.queryByRole('dialog')).toBeNull();
	});

	it('closes once saved, without asking', async () => {
		const ask = vi.fn(() => false);
		vi.stubGlobal('confirm', ask);
		const asked = fakeServer(({ method }) =>
			method === 'GET' ? [{ ...one, name: `${one.name} 2` }] : one
		);
		show();
		await userEvent.click(edit());
		await userEvent.type(name(screen.getByRole('dialog')), ' 2');
		await userEvent.click(screen.getByRole('button', { name: 'Save' }));
		await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
		expect(asked.some((a) => a.method !== 'GET' && a.path === `${path}/${one.id}`)).toBe(true);
		expect(ask).not.toHaveBeenCalled();
		expect(screen.getByRole('button', { name: `Edit ${one.name} 2` })).toBeTruthy();
	});

	it('stays open with the reason when saving fails', async () => {
		fakeServer(() => refusal(409, 'conflict', 'That already exists.'));
		show();
		await userEvent.click(edit());
		await userEvent.click(screen.getByRole('button', { name: 'Save' }));
		const box = screen.getByRole('dialog');
		expect((await within(box).findByRole('alert')).textContent).toContain(
			`There's already a ${kind} called "${one.name}".`
		);
		// Said once, in the pop-up.
		expect(screen.getAllByRole('alert').length).toBe(1);
	});
});
