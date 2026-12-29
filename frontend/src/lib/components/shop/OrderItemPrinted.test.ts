// @vitest-environment jsdom
// What's printed of one item, inside the order's form.
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { OrderLine, Print } from '#lib/api/types.ts';
import OrderItemPrinted from './OrderItemPrinted.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

const item = {
	id: 'i1',
	description: 'Dragon',
	quantity: 6,
	printed: 2,
	printed_by_hand: 1,
	plates: 1,
	plates_printed: 0,
	in_stock: 0,
	from_stock: 0,
	prints: [
		{
			print_id: 'p1',
			name: 'Dragon plate',
			pieces: 1,
			plate_pieces: null,
			plate_objects: null,
			grams: 6,
			share_grams: 6,
			finished_at: null,
			failed: false,
			left_over: 0
		}
	]
} as unknown as OrderLine;
const prints = [
	{ id: 'p2', name: 'Second plate', awaiting_print: false, created_at: '2026-12-20T10:00:00Z' },
	{ id: 'p3', name: 'Sliced only', awaiting_print: true, created_at: '2026-12-21T10:00:00Z' }
] as unknown as Print[];

function show(over: Record<string, unknown> = {}) {
	const on = {
		onprinted: vi.fn(),
		onlink: vi.fn(async () => true),
		onunlink: vi.fn(),
		onstock: vi.fn()
	};
	render(OrderItemPrinted, { item, prints, busy: false, write: true, ...on, ...over });
	return on;
}

describe("what's printed of an item", () => {
	it('ticks it off, or takes how many are done', async () => {
		const on = show();
		const user = userEvent.setup();
		await user.click(screen.getByRole('checkbox', { name: 'Dragon printed' }));
		expect(on.onprinted).toHaveBeenCalledWith(item, 6);
		const many = screen.getByLabelText('How many Dragon are printed');
		await user.clear(many);
		await user.type(many, '4');
		await user.tab();
		expect(on.onprinted).toHaveBeenLastCalledWith(item, 4);
	});

	it('lists its prints, and counts another once asked', async () => {
		const on = show();
		const user = userEvent.setup();
		expect(screen.getByText('Dragon plate')).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Unlink' }));
		expect(on.onunlink).toHaveBeenCalledWith('i1', 'p1');
		expect(screen.queryByLabelText('Print for Dragon')).toBeNull();
		await user.click(screen.getByRole('button', { name: 'Count a print' }));
		expect(screen.queryByRole('option', { name: /Sliced only/ })).toBeNull();
		await user.selectOptions(screen.getByLabelText('Print for Dragon'), 'p2');
		await user.type(screen.getByLabelText('Pieces it made'), '3');
		await user.click(screen.getByRole('button', { name: 'Count it' }));
		expect(on.onlink).toHaveBeenCalledWith('i1', 'p2', 3);
	});

	it('keeps leftovers, takes what it needs from stock, and puts it back', async () => {
		const stocked = {
			...item,
			in_stock: 9,
			from_stock: 1,
			prints: [{ ...item.prints[0], left_over: 22 }]
		};
		const on = show({ item: stocked, takes: true });
		const user = userEvent.setup();
		expect(screen.getByText(/22 left over/)).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Keep as stock' }));
		expect(on.onstock).toHaveBeenLastCalledWith('i1', { keep: 'p1' });
		// It has 2 of 6.
		await user.click(screen.getByRole('button', { name: 'Use 4' }));
		expect(on.onstock).toHaveBeenLastCalledWith('i1', { take: 4 });
		await user.click(screen.getByRole('button', { name: 'Put back' }));
		expect(on.onstock).toHaveBeenLastCalledWith('i1', 'return');
	});

	it('offers no stock to an order past printing, or to a viewer', () => {
		show({ item: { ...item, in_stock: 9 } });
		expect(screen.queryByRole('button', { name: /^Use/ })).toBeNull();
		document.body.replaceChildren();
		show({ item: { ...item, in_stock: 9, from_stock: 1 }, takes: true, write: false });
		expect(screen.queryByRole('button')).toBeNull();
	});

	it('keeps its boxes out of the form around it', () => {
		show();
		const many = screen.getByLabelText('How many Dragon are printed') as HTMLInputElement;
		// So a count out of range, or Enter in it, is nothing to do with Save.
		expect(many.getAttribute('form')).toBe('');
	});

	it('only says how many to someone who can only look', () => {
		show({ write: false });
		expect(screen.getByText(/2\s+of 6 printed/)).toBeTruthy();
		expect(screen.queryByRole('checkbox')).toBeNull();
		expect(screen.queryByRole('button')).toBeNull();
	});
});
