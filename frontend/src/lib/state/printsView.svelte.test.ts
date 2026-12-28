// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeServer, type Asked } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ asset: (p: string) => p }));

import type { Order, Print, PrintOrder } from '#lib/api/types.ts';
import { NO_PRINTER, printerQuery, PrintsView } from './printsView.svelte.ts';

let asked: Asked[];

const done: PrintOrder = {
	order_id: 'o1',
	number: 12,
	status: 'completed',
	item_id: 'i1',
	description: 'Dragon'
};

function print(orders: Print['orders']): Print {
	return { id: 'p1', name: 'Dragon x2', slots: [], orders } as unknown as Print;
}

function order(
	id: string,
	number: number,
	status: string,
	item: string,
	what: string,
	linked: boolean
) {
	return {
		id,
		number,
		status,
		items: [{ id: item, description: what, prints: linked ? [{ print_id: 'p1' }] : [] }]
	} as unknown as Order;
}

beforeEach(() => {
	vi.useFakeTimers();
	asked = fakeServer((a) => {
		if (a.method === 'DELETE')
			return { status: 200, body: order('o1', 12, 'completed', 'i1', 'Dragon', false) };
		if (a.method === 'POST')
			return { status: 200, body: order('o2', 3, 'confirmed', 'i2', 'Vase', true) };
		return [];
	});
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe("a print's order", () => {
	it('is the one the print names, even once that order is done', () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [print([done])];
		view.openOrders = [];
		expect(view.orderOf(view.prints[0])).toEqual(done);
	});

	it('can be taken off a finished order, and moved to an open one', async () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [print([done])];
		view.openOrders = [order('o2', 3, 'confirmed', 'i2', 'Vase', false)];
		await view.forOrder(view.prints[0], 'o2:i2');
		expect(asked.map((a) => `${a.method} ${a.path}`)).toEqual([
			'DELETE /orders/o1/items/i1/prints/p1',
			'POST /orders/o2/items/i2/prints'
		]);
		expect(view.prints[0].orders).toEqual([
			{ order_id: 'o2', number: 3, status: 'confirmed', item_id: 'i2', description: 'Vase' }
		]);
		expect(view.openOrders[0].items[0].prints).toEqual([{ print_id: 'p1' }]);
	});

	it('is cleared with "Not for an order"', async () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [print([done])];
		await view.forOrder(view.prints[0], '');
		expect(asked.map((a) => a.method)).toEqual(['DELETE']);
		expect(view.prints[0].orders).toEqual([]);
		expect(view.error).toBeNull();
	});
});

describe('folding prints', () => {
	const make = (id: string, extra: Partial<Print> = {}) =>
		({ id, name: id, slots: [], orders: [], awaiting_print: false, ...extra }) as unknown as Print;
	const done = make('done', { slots: [{ slot: 1, status: 'logged' }] as Print['slots'] });
	const sliced = make('sliced', { awaiting_print: true });
	const needsSpool = make('needs', { slots: [{ slot: 1, status: 'pending' }] as Print['slots'] });

	it('starts folded, except the prints that need you', () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [done, sliced, needsSpool];
		expect(view.isOpen(done)).toBe(false);
		expect(view.isOpen(sliced)).toBe(true);
		expect(view.isOpen(needsSpool)).toBe(true);
	});

	it('opens and folds one print at a time', () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [done, sliced];
		view.toggle(done);
		expect(view.isOpen(done)).toBe(true);
		view.toggle(sliced);
		expect(view.isOpen(sliced)).toBe(false);
		expect(view.isOpen(done)).toBe(true);
	});

	it('opens or folds every print shown at once', () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.prints = [done, sliced, needsSpool];
		view.openAll(true);
		expect(view.prints.every((p) => view.isOpen(p))).toBe(true);
		expect(view.allOpen).toBe(true);
		view.openAll(false);
		expect(view.prints.some((p) => view.isOpen(p))).toBe(false);
		expect(view.allOpen).toBe(false);
	});
});

describe('the printer filter', () => {
	it('sends the printers picked, and "No printer" as no_printer', () => {
		expect(printerQuery('')).toEqual({ printer_id: undefined, no_printer: undefined });
		expect(printerQuery('a,b')).toEqual({ printer_id: 'a,b', no_printer: undefined });
		expect(printerQuery(`${NO_PRINTER},b`)).toEqual({ printer_id: 'b', no_printer: true });
		expect(printerQuery(NO_PRINTER)).toEqual({ printer_id: undefined, no_printer: true });
	});

	it('asks the server for those prints, with the project, on every page and count', async () => {
		const view = new PrintsView({ onlyPending: false, projectId: 'pj', printers: 'x1c' });
		await view.loadPrints();
		const lists = () => asked.filter((a) => a.path.startsWith('/prints?')).map((a) => a.path);
		expect(lists()).toEqual([
			'/prints?project_id=pj&printer_id=x1c&limit=50',
			'/prints?project_id=pj&printer_id=x1c&pending=true&limit=1'
		]);

		asked.length = 0;
		view.show({ printers: `x1c,${NO_PRINTER}` });
		await vi.runAllTimersAsync();
		expect(view.printers).toBe(`x1c,${NO_PRINTER}`);
		expect(lists()[0]).toBe('/prints?project_id=pj&printer_id=x1c&no_printer=true&limit=50');

		asked.length = 0;
		view.show({ printers: '' });
		await vi.runAllTimersAsync();
		expect(lists()[0]).toBe('/prints?project_id=pj&limit=50');
	});
});
