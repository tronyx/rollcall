// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import SpoolPicker from './SpoolPicker.svelte';

beforeAll(() => {
	// jsdom has no layout, so nothing to scroll.
	Element.prototype.scrollIntoView = () => {};
});

const black = makeSpool({ id: 'black', color_name: 'Black', remaining_weight_g: 600 });
const teal = makeSpool({
	id: 'teal',
	color_name: 'Teal',
	brand_name: 'Polymaker',
	material_code: 'PETG',
	remaining_weight_g: 250,
	location_name: 'Drybox'
});
const red = makeSpool({ id: 'red', color_name: 'Red', remaining_weight_g: 40 });
const spools = [black, teal, red];

function picker(props: Partial<{ value: string | null; none: string | null; disabled: boolean }>) {
	const onpick = vi.fn();
	render(SpoolPicker, { spools, value: null, label: 'Spool for slot 1', onpick, ...props });
	const field = screen.getByRole('combobox', { name: 'Spool for slot 1' }) as HTMLInputElement;
	return { field, onpick };
}

const names = () => screen.getAllByRole('option').map((o) => (o.textContent ?? '').trim());

describe('the spool picker', () => {
	it('shows the picked spool with what is left, and the list only once it is opened', async () => {
		const { field } = picker({ value: 'teal' });
		expect(field.value).toContain('Teal');
		expect(field.value).toContain('250 g');
		expect(screen.queryByRole('listbox')).toBeNull();

		await fireEvent.focus(field);
		expect(names()).toHaveLength(3);
		expect(screen.getByRole('option', { selected: true }).textContent).toContain('Teal');
		// Open, the field is for typing: the picked spool is the hint.
		expect(field.value).toBe('');
	});

	it('narrows the list to the spools that match every word typed', async () => {
		const { field } = picker({});
		await fireEvent.focus(field);
		await fireEvent.input(field, { target: { value: 'petg teal' } });
		expect(names()).toHaveLength(1);
		expect(names()[0]).toContain('Teal');

		await fireEvent.input(field, { target: { value: 'drybox' } });
		expect(names()[0]).toContain('Teal');

		await fireEvent.input(field, { target: { value: 'purple' } });
		expect(screen.queryByRole('option')).toBeNull();
		expect(screen.getByText('No spool matches "purple".')).toBeTruthy();
	});

	it('picks with the arrow keys and Enter', async () => {
		const { field, onpick } = picker({});
		await fireEvent.focus(field);
		await fireEvent.keyDown(field, { key: 'ArrowDown' });
		await fireEvent.keyDown(field, { key: 'ArrowDown' });
		expect(field.getAttribute('aria-activedescendant')).toBe(screen.getAllByRole('option')[2].id);
		// Past the end it starts again at the top.
		await fireEvent.keyDown(field, { key: 'ArrowDown' });
		await fireEvent.keyDown(field, { key: 'ArrowDown' });
		await fireEvent.keyDown(field, { key: 'Enter' });
		expect(onpick).toHaveBeenCalledExactlyOnceWith('teal');
		expect(screen.queryByRole('listbox')).toBeNull();
	});

	it('picks the first match of what was typed with Enter', async () => {
		const { field, onpick } = picker({ value: 'black' });
		await fireEvent.focus(field);
		await fireEvent.input(field, { target: { value: 'red' } });
		await fireEvent.keyDown(field, { key: 'Enter' });
		expect(onpick).toHaveBeenCalledExactlyOnceWith('red');
	});

	it('picks with a tap, and says nothing when the same spool is picked again', async () => {
		const { field, onpick } = picker({ value: 'black' });
		await fireEvent.focus(field);
		await fireEvent.pointerDown(screen.getAllByRole('option')[0]);
		expect(onpick).not.toHaveBeenCalled();
		expect(screen.queryByRole('listbox')).toBeNull();

		await fireEvent.click(field);
		await fireEvent.pointerDown(screen.getAllByRole('option')[2]);
		expect(onpick).toHaveBeenCalledExactlyOnceWith('red');
	});

	it('closes on Escape without picking', async () => {
		const { field, onpick } = picker({ value: 'black' });
		await fireEvent.focus(field);
		await fireEvent.input(field, { target: { value: 'red' } });
		await fireEvent.keyDown(field, { key: 'Escape' });
		expect(screen.queryByRole('listbox')).toBeNull();
		expect(field.value).toContain('Black');
		expect(onpick).not.toHaveBeenCalled();
	});

	it('offers "no spool" first when it has a name for it, but not among search results', async () => {
		const { field, onpick } = picker({ value: 'black', none: 'No spool' });
		await fireEvent.focus(field);
		expect(names()[0]).toBe('No spool');
		expect(names()).toHaveLength(4);

		await fireEvent.input(field, { target: { value: 'bl' } });
		expect(names().some((n) => n === 'No spool')).toBe(false);

		await fireEvent.input(field, { target: { value: '' } });
		await fireEvent.pointerDown(screen.getAllByRole('option')[0]);
		expect(onpick).toHaveBeenCalledExactlyOnceWith(null);
	});

	it('tells apart two spools that read the same by when they were added', async () => {
		const onpick = vi.fn();
		const twin = (id: string, created_at: string) =>
			makeSpool({
				id,
				label_code: null,
				color_name: 'Black',
				remaining_weight_g: 500,
				created_at
			});
		render(SpoolPicker, {
			spools: [twin('a', '2026-01-05T10:00:00Z'), twin('b', '2026-03-09T10:00:00Z'), teal],
			value: null,
			label: 'Spool',
			onpick
		});
		await fireEvent.focus(screen.getByRole('combobox'));
		const [a, b, other] = names();
		expect(a).toContain('added');
		expect(b).toContain('added');
		expect(a).not.toBe(b);
		expect(other).not.toContain('added');
	});

	it('tells apart rolls of one pack, added the same day, by the end of their id', async () => {
		const roll = (id: string) =>
			makeSpool({
				id,
				label_code: null,
				color_name: 'Black',
				remaining_weight_g: 1000,
				created_at: '2026-01-05T10:00:00Z'
			});
		render(SpoolPicker, {
			spools: [
				roll('0198c2d0-0000-7000-8000-00000000a1b2'),
				roll('0198c2d0-0000-7000-8000-00000000c3d4'),
				teal
			],
			value: null,
			label: 'Spool',
			onpick: vi.fn()
		});
		await fireEvent.focus(screen.getByRole('combobox'));
		const [a, b, other] = names();
		expect(a).toContain('id a1b2');
		expect(b).toContain('id c3d4');
		// First on its line, outside what a narrow list cuts off.
		const suffix = screen.getByText(/^id a1b2/);
		expect(suffix.classList).toContain('shrink-0');
		expect(suffix.closest('.truncate')).toBeNull();
		expect(a).not.toContain('added');
		expect(other).not.toMatch(/added|id teal/);
	});

	it('uses the end of the id for all of a group when only some were added on different days', async () => {
		const roll = (id: string, created_at: string) =>
			makeSpool({
				id,
				label_code: null,
				color_name: 'Black',
				remaining_weight_g: 1000,
				created_at
			});
		render(SpoolPicker, {
			spools: [
				roll('spool-aaaa', '2026-01-05T10:00:00Z'),
				roll('spool-bbbb', '2026-01-05T10:00:00Z'),
				roll('spool-cccc', '2026-04-05T10:00:00Z')
			],
			value: null,
			label: 'Spool',
			onpick: vi.fn()
		});
		await fireEvent.focus(screen.getByRole('combobox'));
		expect(names().map((n) => n.match(/id \w{4}/)?.[0])).toEqual(['id aaaa', 'id bbbb', 'id cccc']);
		expect(names().some((n) => n.includes('added'))).toBe(false);
	});

	it('needs nothing more for spools told apart by their label codes', async () => {
		const coded = (id: string, label_code: string) =>
			makeSpool({
				id,
				label_code,
				color_name: 'Black',
				remaining_weight_g: 1000,
				created_at: '2026-01-05T10:00:00Z'
			});
		render(SpoolPicker, {
			spools: [coded('spool-aaaa', 'R-0001'), coded('spool-bbbb', 'R-0002')],
			value: null,
			label: 'Spool',
			onpick: vi.fn()
		});
		await fireEvent.focus(screen.getByRole('combobox'));
		const [a, b] = names();
		expect(a).toContain('#R-0001');
		expect(b).toContain('#R-0002');
		expect(a).not.toMatch(/added|id aaaa/);
		expect(b).not.toMatch(/added|id bbbb/);
	});

	it('shows which twin is picked in the field', async () => {
		const roll = (id: string) =>
			makeSpool({
				id,
				label_code: null,
				color_name: 'Black',
				remaining_weight_g: 1000,
				created_at: '2026-01-05T10:00:00Z'
			});
		render(SpoolPicker, {
			spools: [roll('spool-aaaa'), roll('spool-bbbb'), teal],
			value: 'spool-bbbb',
			label: 'Spool',
			onpick: vi.fn()
		});
		const field = screen.getByRole('combobox') as HTMLInputElement;
		expect(field.value).toMatch(/Black · id bbbb · 1,000 g$/);
	});

	it('does not open while it is disabled', async () => {
		const { field } = picker({ disabled: true });
		await fireEvent.click(field);
		expect(screen.queryByRole('listbox')).toBeNull();
	});
});
