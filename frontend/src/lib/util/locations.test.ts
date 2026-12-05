import { describe, expect, it } from 'vitest';
import type { Location } from '#lib/api/types.ts';
import {
	free,
	inTreeOrder,
	locationLabel,
	placeable,
	roomFor,
	roomNote,
	withInsides
} from './locations.ts';

const loc = (name: string, access: Location['access'], owner: string | null = null): Location => ({
	id: name,
	name,
	kind: 'shelf',
	description: null,
	sort_order: 0,
	access,
	owner_username: owner,
	share_count: 0,
	parent_id: null,
	capacity: null,
	spools_here: 0
});
const all = [
	loc('Mine', 'owner'),
	loc('Alice edit', 'edit', 'alice'),
	loc('Alice view', 'view', 'alice'),
	loc('Sam edit', 'edit', 'sam')
];
const names = (l: Location[]) => l.map((x) => x.name);

describe('locations', () => {
	it('labels shared locations with their owner', () => {
		expect(locationLabel(all[0])).toBe('Mine');
		expect(locationLabel(all[1])).toBe('Alice edit (alice)');
	});
	it('puts a new spool anywhere you can add to', () => {
		expect(names(placeable(all))).toEqual(['Mine', 'Alice edit', 'Sam edit']);
	});
	it('keeps a spool with its owner', () => {
		expect(names(placeable(all, { owner_username: null }))).toEqual(['Mine']);
		expect(names(placeable(all, { owner_username: 'alice' }))).toEqual(['Alice edit']);
	});
	it('nests locations', () => {
		const garage = loc('Garage', 'owner');
		const shelf = { ...loc('Shelf', 'owner'), parent_id: 'Garage' };
		const box = { ...loc('Box', 'owner'), parent_id: 'Shelf', capacity: 4, spools_here: 3 };
		const desk = loc('Desk', 'owner');
		const tree = [box, desk, shelf, garage];
		expect(locationLabel(box, tree)).toBe('Garage › Shelf › Box');
		expect(locationLabel(box)).toBe('Box');
		expect(inTreeOrder(tree).map((x) => `${x.depth}${x.location.name}`)).toEqual([
			'0Desk',
			'0Garage',
			'1Shelf',
			'2Box'
		]);
		expect([...withInsides(shelf, tree)].sort()).toEqual(['Box', 'Shelf']);
		// A parent that isn't listed (not shared with you) puts it at the top.
		expect(inTreeOrder([box]).map((x) => x.depth)).toEqual([0]);
	});
	it('says how much room is left', () => {
		const box = { ...loc('Box', 'owner'), capacity: 4, spools_here: 3 };
		expect(free(box)).toBe(1);
		expect(roomNote(box)).toBe(' · 1 free');
		expect(roomNote({ ...box, spools_here: 5 })).toBe(' · full');
		expect(roomNote(loc('Shelf', 'owner'))).toBe('');
	});
});

describe('roomFor', () => {
	const at = (capacity: number | null, here: number): Location => ({
		...loc('L', 'owner'),
		capacity,
		spools_here: here
	});

	it('has room when nothing says how many fit, or they fit', () => {
		expect(roomFor(at(null, 40))).toBe('room');
		expect(roomFor(at(8, 7))).toBe('room');
		expect(roomFor(at(1, 0))).toBe('room');
		expect(roomFor(at(8, 8), 0)).toBe('room');
	});

	it('knows a slot for one spool that has one', () => {
		expect(roomFor(at(1, 1))).toBe('slot_taken');
		expect(roomFor(at(1, 2))).toBe('slot_taken');
	});

	it('is over when a shelf would hold more than it says', () => {
		expect(roomFor(at(8, 8))).toBe('over');
		expect(roomFor(at(8, 6), 3)).toBe('over');
		expect(roomFor(at(8, 6), 2)).toBe('room');
		// Several spools into an empty slot for one.
		expect(roomFor(at(1, 0), 2)).toBe('over');
	});
});
