import { describe, expect, it } from 'vitest';
import {
	moved,
	needLine,
	orderLinesToQueue,
	queueEntriesFor,
	timeLeft,
	type OrderLineToQueue
} from './queue.ts';

describe('print queue', () => {
	it('moves an entry up or down, staying in the list', () => {
		expect(moved(['a', 'b', 'c'], 'c', -1)).toEqual(['a', 'c', 'b']);
		expect(moved(['a', 'b', 'c'], 'a', 1)).toEqual(['b', 'a', 'c']);
		expect(moved(['a', 'b', 'c'], 'a', -1)).toEqual(['a', 'b', 'c']);
		expect(moved(['a', 'b', 'c'], 'c', 1)).toEqual(['a', 'b', 'c']);
	});

	it('says what an entry still needs', () => {
		const need = {
			filament_type: 'PETG',
			color_hex: '#FF0000',
			grams: 31.5,
			in_stock_g: 25,
			short_g: 6.5
		};
		expect(needLine(need)).toBe('31.5 g PETG (6.5 g short)');
		expect(needLine({ ...need, short_g: 0 })).toBe('31.5 g PETG');
		expect(needLine({ ...need, filament_type: null, short_g: 0 })).toBe('31.5 g filament');
	});

	it('adds up the time left', () => {
		expect(timeLeft({ copies: 3, done: 1, seconds_each: 3600 })).toBe(7200);
		expect(timeLeft({ copies: 3, done: 3, seconds_each: 3600 })).toBe(0);
		expect(timeLeft({ copies: 3, done: 0, seconds_each: null })).toBeNull();
	});

	it('offers the open order items of a model not queued yet', () => {
		const line = (id: string, model_id: string | null, quantity: number, printed: number) => ({
			id,
			description: id,
			model_id,
			model_name: model_id && `Model ${model_id}`,
			quantity,
			printed
		});
		const orders = [
			{
				id: 'o1',
				number: 7,
				customer_name: 'Ada',
				items: [line('dragon', 'm1', 3, 1), line('done', 'm2', 2, 2), line('custom', null, 1, 0)]
			},
			{ id: 'o2', number: 8, customer_name: null, items: [line('cat', 'm3', 1, 0)] }
		];
		// m3 is already in the queue with copies to go.
		const queued = [{ model_id: 'm3', copies: 2, done: 0 }];
		expect(orderLinesToQueue(orders, queued)).toEqual([
			{
				order_id: 'o1',
				number: 7,
				customer_name: 'Ada',
				line_id: 'dragon',
				description: 'dragon',
				model_id: 'm1',
				model_name: 'Model m1',
				plates: 1,
				left: 2
			}
		]);
		// Once that entry is done, the cat is offered again.
		expect(orderLinesToQueue(orders, [{ model_id: 'm3', copies: 2, done: 2 }])).toHaveLength(2);
	});

	it('offers what the queue leaves of other orders for a model already queued', () => {
		const order = (id: string, number: number, quantity: number) => ({
			id,
			number,
			customer_name: null,
			items: [
				{
					id: `${id}-cat`,
					description: 'Cat',
					model_id: 'm3',
					model_name: 'Cat',
					quantity,
					printed: 0
				}
			]
		});
		// Newest first, as the orders come; the oldest is covered first.
		const orders = [order('o3', 9, 2), order('o2', 8, 2), order('o1', 7, 1)];
		// Three copies to go: order 7's one and two of order 8's.
		const queued = [
			{ model_id: 'm3', copies: 4, done: 2 },
			{ model_id: 'm3', copies: 1, done: 0 }
		];
		expect(orderLinesToQueue(orders, queued).map((l) => [l.number, l.left])).toEqual([[9, 2]]);
		// With one copy to go, order 8 still needs both and order 7 nothing.
		expect(
			orderLinesToQueue(orders, [{ model_id: 'm3', copies: 1, done: 0 }]).map((l) => [
				l.number,
				l.left
			])
		).toEqual([
			[9, 2],
			[8, 2]
		]);
		// Two copies to go: order 8 needs one more.
		expect(
			orderLinesToQueue(orders, [{ model_id: 'm3', copies: 2, done: 0 }]).map((l) => [
				l.number,
				l.left
			])
		).toEqual([
			[9, 2],
			[8, 1]
		]);
	});

	it('counts an entry for order items toward those items, pieces and all', () => {
		const order = (id: string, number: number, quantity: number, printed = 0) => ({
			id,
			number,
			customer_name: null,
			items: [
				{
					id: `${id}-clip`,
					description: 'Clip',
					model_id: 'm1',
					model_name: 'Clip',
					quantity,
					printed
				}
			]
		});
		const orders = [order('o1', 7, 8), order('o2', 8, 20, 6), order('o3', 9, 10)];
		// One entry for 8 of order 7 and 14 of order 8, at 14 a plate; the
		// pieces it's for count whatever's been printed, as its prints are
		// linked to the orders.
		const queued = [
			{
				model_id: 'm1',
				copies: 2,
				done: 1,
				pieces_each: 14,
				for_items: [
					{ order_item_id: 'o1-clip', pieces: 8 },
					{ order_item_id: 'o2-clip', pieces: 14 }
				]
			}
		];
		expect(orderLinesToQueue(orders, queued).map((l) => [l.number, l.left])).toEqual([[9, 10]]);
		// An entry for no orders covers its pieces to go, oldest order first.
		const loose = [{ model_id: 'm1', copies: 1, done: 0, pieces_each: 14, for_items: [] }];
		expect(orderLinesToQueue(orders, loose).map((l) => [l.number, l.left])).toEqual([
			[8, 8],
			[9, 10]
		]);
	});

	it('queues an item of several plates once a plate', () => {
		const line = (line_id: string, model_id: string, left: number, plates: number) =>
			({ line_id, model_id, left, plates }) as OrderLineToQueue;
		expect(
			queueEntriesFor([
				line('clip', 'm1', 8, 1),
				line('castle', 'm2', 2, 3),
				line('clip2', 'm1', 6, 1)
			])
		).toEqual([
			{
				model_id: 'm1',
				for_items: [
					{ order_item_id: 'clip', pieces: 8 },
					{ order_item_id: 'clip2', pieces: 6 }
				]
			},
			...[1, 2, 3].map((plate) => ({
				model_id: 'm2',
				plate,
				pieces_each: 1,
				for_items: [{ order_item_id: 'castle', pieces: 2 }]
			}))
		]);
	});

	it("counts an item's plates once: three entries for 2 pieces cover 2, not 6", () => {
		const orders = [
			{
				id: 'o1',
				number: 7,
				customer_name: null,
				items: [
					{
						id: 'castle',
						description: 'Castle',
						model_id: 'm2',
						model_name: 'Castle',
						quantity: 5,
						printed: 0,
						plates: 3
					}
				]
			}
		];
		const on = (plate: number) => ({
			model_id: 'm2',
			plate,
			copies: 2,
			done: 0,
			for_items: [{ order_item_id: 'castle', pieces: 2 }]
		});
		expect(orderLinesToQueue(orders, [on(1), on(2), on(3)]).map((l) => l.left)).toEqual([3]);
		// One plate finished and cleared: the others still cover them.
		expect(orderLinesToQueue(orders, [on(2), on(3)]).map((l) => l.left)).toEqual([3]);
		// Queued twice over: 4 pieces.
		expect(
			orderLinesToQueue(orders, [on(1), on(2), on(3), on(1), on(2), on(3)]).map((l) => l.left)
		).toEqual([1]);
	});
});
