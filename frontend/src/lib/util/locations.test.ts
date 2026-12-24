import { describe, expect, it } from 'vitest';
import type { Location } from '#lib/api/types.ts';
import {
	free,
	heldNote,
	inTreeOrder,
	locationLabel,
	locationPath,
	placeable,
	roomFor,
	roomNote,
	shelfNote,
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
	spools_here: 0,
	spools_in_printers: 0,
	is_shelf: false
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
	it('offers the Shelf wherever a spool can go, whatever kinds are around it', () => {
		const shelf = { ...loc('Shelf', 'owner'), is_shelf: true };
		const box = { ...loc('Box', 'owner'), kind: 'dry_box' as const };
		for (const list of [placeable([box, shelf]), placeable([box, shelf], { owner_username: null })])
			expect(names(inTreeOrder(list).map((x) => x.location))).toEqual(['Box', 'Shelf']);
	});
	it('marks the Shelf once it has another name', () => {
		const shelf = { ...loc('Shelf', 'owner'), is_shelf: true };
		const rack = { ...loc('Garage rack', 'owner'), is_shelf: true };
		const box = { ...loc('Box', 'owner'), parent_id: 'Garage rack' };
		expect(shelfNote(shelf)).toBe('');
		expect(shelfNote({ ...shelf, name: ' shelf ' })).toBe('');
		expect(shelfNote({ ...shelf, name: 'The Shelf' })).toBe('');
		expect(shelfNote({ ...shelf, name: 'Shelf 2' })).toBe(' (the Shelf)');
		expect(shelfNote(rack)).toBe(' (the Shelf)');
		expect(shelfNote(loc('Garage rack', 'owner'))).toBe('');
		expect(locationLabel(shelf)).toBe('Shelf');
		expect(locationLabel(rack)).toBe('Garage rack (the Shelf)');
		// In a sentence it goes by its name.
		expect(locationPath(rack)).toBe('Garage rack');
		expect(locationPath(loc('Alice edit', 'edit', 'alice'))).toBe('Alice edit (alice)');
		// Only the Shelf itself: not the locations inside it.
		expect(locationLabel(box, [rack, box])).toBe('Garage rack › Box');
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

describe('heldNote', () => {
	const at = (capacity: number | null, here: number, loaded = 0): Location => ({
		...loc('L', 'owner'),
		capacity,
		spools_here: here,
		spools_in_printers: loaded
	});

	it('says how many spools are there, and of how many', () => {
		expect(heldNote(at(null, 0))).toBe('');
		expect(heldNote(at(null, 1))).toBe('1 spool');
		expect(heldNote(at(null, 3))).toBe('3 spools');
		expect(heldNote(at(4, 2))).toBe('2 of 4 spools');
		expect(heldNote(at(4, 4))).toBe('4 of 4 spools · full');
	});

	it('says how many of its spools are in printers, which take no room', () => {
		expect(heldNote(at(null, 0, 1))).toBe('+1 in printers');
		expect(heldNote(at(null, 2, 1))).toBe('2 spools · +1 in printers');
		expect(heldNote(at(1, 0, 1))).toBe('0 of 1 spools · +1 in printers');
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
