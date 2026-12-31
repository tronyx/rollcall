// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';

const api = vi.hoisted(() => ({
	countSuggested: vi.fn(),
	setNotForOrder: vi.fn(async () => undefined),
	unlinkOrderPrint: vi.fn(async () => ({})),
	keepLeftover: vi.fn(async () => ({}))
}));
vi.mock('#lib/api/client.ts', async (original) => ({
	...(await original<typeof import('#lib/api/client.ts')>()),
	api
}));

const { default: Note } = await import('./PrintSuggestionNote.svelte');

const part = (n: number, pieces: number) => ({
	order_id: `o${n}`,
	number: n,
	customer_name: n === 7 ? 'Ada' : null,
	item_id: `i${n}`,
	description: 'Clip',
	pieces,
	left_over: 0
});
const suggestion = {
	print_id: 'p1',
	print_name: 'Clips',
	finished_at: '2026-12-29T10:00:00Z',
	model_id: 'm1',
	pieces: 8,
	parts: [part(7, 6), part(8, 2)]
};

describe('a print suggestion', () => {
	it('counts the print toward its orders with one press, and undoes it', async () => {
		api.countSuggested.mockResolvedValueOnce(suggestion);
		const onchange = vi.fn();
		render(Note, { suggestion, write: true, onchange });
		expect(screen.getByRole('status').textContent).toMatch(
			/Count 8\s+toward #7 · Ada \(6\), #8 \(2\)/
		);
		await fireEvent.click(screen.getByRole('button', { name: 'Count it' }));
		expect(api.countSuggested).toHaveBeenCalledWith('p1');
		expect(await screen.findByText(/Counted toward/)).toBeTruthy();
		expect(onchange).toHaveBeenCalledTimes(1);
		await fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
		expect(api.unlinkOrderPrint).toHaveBeenCalledWith('o7', 'i7', 'p1');
		expect(api.unlinkOrderPrint).toHaveBeenCalledWith('o8', 'i8', 'p1');
		expect(await screen.findByRole('button', { name: 'Count it' })).toBeTruthy();
	});

	it('offers to keep what is left over once it is counted', async () => {
		api.countSuggested.mockResolvedValueOnce({
			...suggestion,
			parts: [part(7, 6), { ...part(8, 2), left_over: 22 }]
		});
		render(Note, { suggestion, write: true, onchange: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Count it' }));
		await fireEvent.click(await screen.findByRole('button', { name: 'Keep as stock' }));
		expect(api.keepLeftover).toHaveBeenCalledWith('o8', 'i8', 'p1');
		expect(await screen.findByText(/22 kept as stock/)).toBeTruthy();
		// Its stock would be left behind.
		expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
	});

	it('marks a print not for an order, and undoes that', async () => {
		render(Note, { suggestion, write: true, onchange: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Not for an order' }));
		expect(api.setNotForOrder).toHaveBeenCalledWith('p1', true);
		expect(await screen.findByText('Marked as not for an order.', { exact: false })).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
		expect(api.setNotForOrder).toHaveBeenLastCalledWith('p1', false);
	});

	it('only says what it would count, for a viewer', () => {
		render(Note, { suggestion, write: false, onchange: () => {} });
		expect(screen.queryByRole('button')).toBeNull();
	});
});
