import type { Location, Spool } from '#lib/api/types.ts';

/** The deepest a location can sit inside others; also stops a bad loop. */
const MAX_DEPTH = 8;

/** The locations `l` sits inside, outermost first. */
export function ancestors(l: Location, all: Location[]): Location[] {
	const byId = new Map(all.map((x) => [x.id, x]));
	const out: Location[] = [];
	let at = l.parent_id ? byId.get(l.parent_id) : undefined;
	while (at && out.length < MAX_DEPTH && at.id !== l.id) {
		out.unshift(at);
		at = at.parent_id ? byId.get(at.parent_id) : undefined;
	}
	return out;
}

/**
 * A location's name, with the ones it sits in ("Garage › Dry box") when you
 * pass them all, and its owner's when someone shared it with you.
 */
export function locationLabel(l: Location, all: Location[] = []): string {
	return withOwner(l, path(l, all) + shelfNote(l));
}

/** As `locationLabel` but without the Shelf's mark: for a sentence, such as "Moved to …". */
export function locationPath(l: Location, all: Location[] = []): string {
	return withOwner(l, path(l, all));
}

const path = (l: Location, all: Location[]) =>
	[...ancestors(l, all), l].map((x) => x.name).join(' › ');
const withOwner = (l: Location, name: string) =>
	l.owner_username ? `${name} (${l.owner_username})` : name;

/**
 * " (the Shelf)" for your Shelf once it's renamed, so it's still known as
 * the one that can't be deleted; "" for any other location, or a Shelf
 * still called that (or "The Shelf").
 */
export function shelfNote(l: Pick<Location, 'name' | 'is_shelf'>): string {
	// A half-read location (no name yet) has nothing to mark.
	const said = /^(the\s+)?shelf$/i.test(l.name?.trim() ?? 'shelf');
	return l.is_shelf && !said ? ' (the Shelf)' : '';
}

/** Spots left, or null when the location doesn't say how many spools fit. */
export function free(l: Location): number | null {
	return l.capacity == null ? null : Math.max(0, l.capacity - l.spools_here);
}

/**
 * What a location holds, for the list of locations: "3 spools", "2 of 4
 * spools · full", and "+1 in printers" for those of its spools loaded in a
 * printer, which take no room in it.
 */
export function heldNote(l: Location): string {
	const n = l.spools_here;
	const here =
		l.capacity == null
			? n
				? `${n} ${n === 1 ? 'spool' : 'spools'}`
				: ''
			: `${n} of ${l.capacity} spools${n >= l.capacity ? ' · full' : ''}`;
	const loaded = l.spools_in_printers ? `+${l.spools_in_printers} in printers` : '';
	return [here, loaded].filter(Boolean).join(' · ');
}

/** " · full" or " · 2 free" for a location with a capacity, for pickers. */
export function roomNote(l: Location): string {
	const n = free(l);
	if (n === null) return '';
	return n === 0 ? ' · full' : ` · ${n} free`;
}

/**
 * The locations with each one's insides right after it, in the order given,
 * with how deep each sits. A location whose parent isn't in the list is at
 * the top.
 */
export function inTreeOrder(all: Location[]): { location: Location; depth: number }[] {
	const ids = new Set(all.map((l) => l.id));
	const children = new Map<string | null, Location[]>();
	for (const l of all) {
		const parent = l.parent_id && ids.has(l.parent_id) ? l.parent_id : null;
		children.set(parent, [...(children.get(parent) ?? []), l]);
	}
	const out: { location: Location; depth: number }[] = [];
	const seen = new Set<string>();
	const walk = (parent: string | null, depth: number) => {
		for (const l of children.get(parent) ?? []) {
			if (seen.has(l.id)) continue;
			seen.add(l.id);
			out.push({ location: l, depth });
			if (depth < MAX_DEPTH) walk(l.id, depth + 1);
		}
	};
	walk(null, 0);
	// Anything caught in a loop still shows.
	for (const l of all) if (!seen.has(l.id)) out.push({ location: l, depth: 0 });
	return out;
}

/** `l` and every location inside it, for keeping a location out of its own insides. */
export function withInsides(l: Location, all: Location[]): Set<string> {
	const out = new Set([l.id]);
	let grew = true;
	while (grew) {
		grew = false;
		for (const x of all) {
			if (x.parent_id && out.has(x.parent_id) && !out.has(x.id)) {
				out.add(x.id);
				grew = true;
			}
		}
	}
	return out;
}

/**
 * The locations a spool can go in. A new spool: yours, or one shared with you
 * to edit (the spool is then its owner's). An existing spool stays with its
 * owner: yours go in your locations, a shared one in its owner's locations
 * that you can edit.
 */
export function placeable(
	locations: Location[],
	spool?: Pick<Spool, 'owner_username'>
): Location[] {
	if (!spool) return locations.filter((l) => l.access !== 'view');
	if (!spool.owner_username) return locations.filter((l) => l.access === 'owner');
	return locations.filter((l) => l.access === 'edit' && l.owner_username === spool.owner_username);
}

/**
 * What putting `adding` more spools in a location would do to its room:
 * `room` (they fit, or it doesn't say how many fit), `slot_taken` (it holds
 * one spool and has one: an AMS slot, a dryer), or `over` (more than it
 * says fit).
 */
export function roomFor(l: Location, adding = 1): 'room' | 'slot_taken' | 'over' {
	if (l.capacity == null || adding <= 0) return 'room';
	if (l.spools_here + adding <= l.capacity) return 'room';
	return l.capacity === 1 && l.spools_here >= 1 ? 'slot_taken' : 'over';
}
