// The print queue: ordering it, and saying what's left.
import type { QueueNeed } from '#lib/api/types.ts';

/** The ids with `id` moved one place up (-1) or down (1), if it can go. */
export function moved(ids: string[], id: string, by: -1 | 1): string[] {
	const i = ids.indexOf(id);
	const j = i + by;
	if (i < 0 || j < 0 || j >= ids.length) return ids;
	const out = [...ids];
	[out[i], out[j]] = [out[j], out[i]];
	return out;
}

/** `31.5 g PETG (6.5 g short)`. */
export function needLine(n: QueueNeed): string {
	const g = `${Number(n.grams.toFixed(1))} g ${n.filament_type ?? 'filament'}`;
	return n.short_g > 0 ? `${g} (${Number(n.short_g.toFixed(1))} g short)` : g;
}

/** Seconds of printing left, or null when the 3MF doesn't say. */
export function timeLeft(e: { copies: number; done: number; seconds_each: number | null }) {
	if (e.seconds_each == null) return null;
	return Math.max(0, e.copies - e.done) * e.seconds_each;
}

type OrderLike = {
	id: string;
	number: number;
	customer_name: string | null;
	items: {
		id: string;
		description: string;
		model_id: string | null;
		model_name: string | null;
		quantity: number;
		printed: number;
	}[];
};

/** An open order's item that could go in the queue. */
export type OrderLineToQueue = {
	order_id: string;
	number: number;
	customer_name: string | null;
	line_id: string;
	description: string;
	model_id: string;
	model_name: string | null;
	/** Pieces still to print. */
	left: number;
};

/** A queue entry, as far as covering orders goes. */
type QueuedLike = {
	model_id: string;
	copies: number;
	done: number;
	/** Pieces a copy makes; 1 when left out. */
	pieces_each?: number;
	/** The order items it prints for. */
	for_items?: { order_item_id: string; pieces: number }[];
};

/** Open order items of a model with pieces still to print, less what the
 * queue already has for them. An entry for order items covers their
 * pieces, printed or not, as its prints are linked to the orders. An entry
 * for no order covers its pieces to go, oldest orders first. */
export function orderLinesToQueue(orders: OrderLike[], queue: QueuedLike[]): OrderLineToQueue[] {
	const linked = new Map<string, number>();
	const waiting = new Map<string, number>();
	for (const e of queue) {
		if (e.for_items?.length) {
			for (const f of e.for_items)
				linked.set(f.order_item_id, (linked.get(f.order_item_id) ?? 0) + f.pieces);
			continue;
		}
		const toGo = (e.copies - e.done) * (e.pieces_each ?? 1);
		if (toGo > 0) waiting.set(e.model_id, (waiting.get(e.model_id) ?? 0) + toGo);
	}
	// What each item still needs once the queue's pieces are shared out.
	const needs = new Map<string, number>();
	for (const o of [...orders].sort((a, b) => a.number - b.number)) {
		for (const i of o.items) {
			const left = i.quantity - i.printed - (linked.get(i.id) ?? 0);
			if (!i.model_id || left <= 0) continue;
			const covered = Math.min(left, waiting.get(i.model_id) ?? 0);
			waiting.set(i.model_id, (waiting.get(i.model_id) ?? 0) - covered);
			needs.set(i.id, left - covered);
		}
	}
	const out: OrderLineToQueue[] = [];
	for (const o of orders) {
		for (const i of o.items) {
			const left = needs.get(i.id) ?? 0;
			if (!i.model_id || left <= 0) continue;
			out.push({
				order_id: o.id,
				number: o.number,
				customer_name: o.customer_name,
				line_id: i.id,
				description: i.description,
				model_id: i.model_id,
				model_name: i.model_name,
				left
			});
		}
	}
	return out;
}
