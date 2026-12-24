// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location, Spool } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';
import { takeScan } from '#lib/state/scan.svelte.ts';
import { resetLookups } from '#lib/state/lookups.svelte.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ replaceState: vi.fn(), goto: vi.fn() }));
// A camera that opens and reads nothing: the tests hand the page its scans.
vi.mock('#lib/util/camera.ts', () => ({
	cameraAvailable: () => true,
	cameraError: () => 'No camera.',
	frameReader: async () => async () => null,
	openRearCamera: () => new Promise(() => {}),
	stopCamera: () => {}
}));
// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
};
// The page's address, which a test can change before it renders the page.
const address = vi.hoisted(() => ({ url: new URL('http://rollcall.test/spools/stocktake') }));
vi.mock('$app/state', () => ({
	page: {
		get url() {
			return address.url;
		},
		state: {}
	}
}));

const SHELF = '0198c2d0-0000-7000-8000-00000000000a';
const BOX = '0198c2d0-0000-7000-8000-00000000000b';
const FAR = '0198c2d0-0000-7000-8000-0000000000ff';
/** A box inside the dry box. */
const INNER = '0198c2d0-0000-7000-8000-00000000000c';
const hoursAgo = (h: number) => new Date(Date.now() - h * 3600_000).toISOString();

function location(id: string, name: string, over: Partial<Location> = {}): Location {
	return {
		id,
		name,
		kind: 'shelf',
		description: null,
		capacity: null,
		parent_id: null,
		is_shelf: false,
		access: 'owner',
		owner_username: null,
		share_count: 0,
		sort_order: 0,
		...over
	} as Location;
}

const red = makeSpool({
	id: '0198c2d0-0000-7000-8000-0000000000a1',
	color_name: 'Red',
	location_id: BOX,
	location_name: 'Dry box'
});
const blue = makeSpool({
	id: '0198c2d0-0000-7000-8000-0000000000a2',
	color_name: 'Blue',
	location_id: BOX,
	location_name: 'Dry box'
});
const YELLOW = '0198c2d0-0000-7000-8000-0000000000a3';
/** Kept in the dry box, but Rollcall has it loaded in a printer. */
const yellow = makeSpool({
	id: YELLOW,
	color_name: 'Yellow',
	location_id: BOX,
	location_name: 'Dry box',
	in_printers: [{ printer_id: 'p1', printer_name: 'X1C', slot: 2 }]
});
const green = makeSpool({
	id: FAR,
	color_name: 'Green',
	location_id: SHELF,
	location_name: 'The Shelf'
});

/** A server with the Shelf and a dry box, two spools expected in the box. */
function server(
	opts: {
		expected?: Spool[];
		failCheck?: string;
		wouldEmpty?: boolean;
		loaded?: Spool;
		/** More locations, such as ones shared with you. */
		places?: Location[];
		/** What the Shelf is called, if not "The Shelf". */
		shelfName?: string;
		/** More spools, by id. */
		more?: Spool[];
		/** NFC tag serial numbers, to the spool each is linked to. */
		tags?: Record<string, string>;
	} = {}
): Asked[] {
	const spools: Record<string, Spool> = {
		[red.id]: red,
		[blue.id]: blue,
		[FAR]: green,
		[YELLOW]: opts.loaded ?? yellow,
		...Object.fromEntries((opts.more ?? []).map((s) => [s.id, s]))
	};
	return fakeServer(answer);
	function answer({ method, path, body }: Asked): unknown {
		if (path === '/locations')
			return [
				location(SHELF, opts.shelfName ?? 'The Shelf', { is_shelf: true }),
				location(BOX, 'Dry box'),
				location(INNER, 'Small box', { parent_id: BOX }),
				...(opts.places ?? [])
			];
		const tag = path.match(/^\/spools\/by-tag\/(\w+)$/);
		if (tag) {
			const id = opts.tags?.[tag[1]];
			return id ? { status: 200, body: spools[id] } : refusal(404, 'not_found', 'No such tag.');
		}
		if (method === 'GET' && path.startsWith('/spools?')) return opts.expected ?? [red, blue];
		if (path === '/spools/batch') return { changed: 1, failed: [] };
		const one = path.match(/^\/spools\/([^/?]+)(\/\w+)?/);
		if (one) {
			const s = spools[one[1]];
			if (one[2] === '/checked' && opts.failCheck === s.id)
				return refusal(500, 'internal', 'Something broke.');
			const weight = body as { allow_empty?: boolean } | null;
			if (one[2] === '/checked' && opts.wouldEmpty && weight?.allow_empty === false)
				return refusal(409, 'would_empty', '0 g left would mark the spool used up.');
			if (one[2] === '/shelf') {
				const to = (body as { location_id: string }).location_id;
				spools[s.id] = { ...s, in_printers: [], location_id: to, location_name: 'Dry box' };
				return { status: 200, body: spools[s.id] };
			}
			// A spool has a `status`, so it goes in `body`: not taken for a reply's.
			if (one[2] === '/checked')
				return {
					status: 200,
					body: { ...s, last_checked_at: '2026-12-24T12:00:00Z' } satisfies Spool
				};
			if (one[2] === '/move') {
				const to = (body as { location_id: string }).location_id;
				spools[s.id] = { ...s, location_id: to, location_name: 'Dry box' };
				return { spool: spools[s.id], moved_out: [] };
			}
			return { status: 200, body: s };
		}
		return [];
	}
}

/** The "2 of 3 seen" line. */
function counted(): string {
	return screen.getByText(/\d+ of \d+ seen/).textContent ?? '';
}

async function start(name = 'Dry box') {
	const pick = await screen.findByLabelText('Location');
	await waitFor(() => expect(within(pick).getByRole('option', { name })).toBeTruthy());
	await fireEvent.change(pick, { target: { value: BOX } });
	await fireEvent.click(screen.getByRole('button', { name: 'Start' }));
	await screen.findByText('Red');
}

describe('a stocktake', () => {
	afterEach(() => {
		vi.unstubAllGlobals();
		sessionStorage.clear();
		// Each test's server has its own locations.
		resetLookups();
		address.url = new URL('http://rollcall.test/spools/stocktake');
	});

	it('lists the spools expected at the location and marks one seen by a tap', async () => {
		const asked = server();
		render(Page);
		await start();
		expect(asked.some((a) => a.path.startsWith(`/spools?location_id=${BOX}`))).toBe(true);
		expect(counted()).toContain('0 of 2 seen');

		const row = screen.getByText('Red').closest('li') as HTMLElement;
		await fireEvent.click(within(row).getByRole('button', { name: 'Mark Red seen' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === `/spools/${red.id}/checked`)).toBe(
				true
			)
		);
		await waitFor(() => expect(counted()).toContain('1 of 2 seen'));
	});

	it('offers to move a scanned spool that Rollcall has elsewhere', async () => {
		const asked = server();
		render(Page);
		await start();

		takeScan(FAR);
		const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
		expect(within(found).getByText('Green')).toBeTruthy();
		expect(found.textContent).toContain('The Shelf');
		// Seen elsewhere isn't checked until it's moved.
		expect(asked.some((a) => a.path === `/spools/${FAR}/checked`)).toBe(false);

		await fireEvent.click(within(found).getByRole('button', { name: 'Move it here' }));
		await waitFor(() => {
			const move = asked.find((a) => a.path === `/spools/${FAR}/move`);
			expect(move?.body).toEqual({ location_id: BOX });
		});
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === `/spools/${FAR}/checked`)).toBe(
				true
			)
		);
		await waitFor(() => expect(counted()).toContain('1 of 3 seen'));
	});

	it('marks a scanned spool seen when it is expected here', async () => {
		const asked = server();
		render(Page);
		await start();
		takeScan(blue.id);
		await waitFor(() =>
			expect(
				asked.some((a) => a.method === 'POST' && a.path === `/spools/${blue.id}/checked`)
			).toBe(true)
		);
	});

	it('ends with a summary, and the spools not seen can be moved, marked empty or archived', async () => {
		const asked = server();
		render(Page);
		await start();
		const row = screen.getByText('Red').closest('li') as HTMLElement;
		await fireEvent.click(within(row).getByRole('button', { name: 'Mark Red seen' }));
		await waitFor(() => expect(counted()).toContain('1 of 2 seen'));

		await fireEvent.click(screen.getByRole('button', { name: 'Finish' }));
		const seen = await screen.findByRole('region', { name: 'Seen' });
		expect(within(seen).getByText('Red')).toBeTruthy();
		const missing = screen.getByRole('region', { name: 'Not seen' });
		expect(within(missing).getByText('Blue')).toBeTruthy();
		// Nothing changes without a tap.
		expect(asked.some((a) => a.path === '/spools/batch')).toBe(false);

		await fireEvent.click(within(missing).getByRole('button', { name: 'Mark Blue empty' }));
		await waitFor(() => {
			const batch = asked.find((a) => a.path === '/spools/batch');
			expect(batch?.body).toEqual({ action: 'status', status: 'empty', ids: [blue.id] });
		});
		await within(missing).findByText('Marked empty.');
		expect(within(missing).queryByRole('button', { name: 'Archive Blue' })).toBeNull();
	});

	it.each([
		// Its home is the counted location, or a box in it: it goes back there.
		['the dry box', BOX, null],
		['a box in the dry box', INNER, null],
		// Its home is somewhere else: it comes here.
		['the Shelf', SHELF, BOX]
	])(
		'puts a spool loaded in a printer, kept in %s, back on the shelf here',
		async (_, home, sent) => {
			const asked = server({ loaded: { ...yellow, location_id: home } });
			render(Page);
			await start();
			takeScan(YELLOW);
			const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
			expect(found.textContent).toContain('loaded in X1C');
			await fireEvent.click(within(found).getByRole('button', { name: 'Back to shelf here' }));
			await waitFor(() => {
				const shelf = asked.find((a) => a.path === `/spools/${YELLOW}/shelf`);
				expect(shelf?.body).toEqual({ location_id: sent });
			});
			expect(asked.some((a) => a.path === `/spools/${YELLOW}/move`)).toBe(false);
			await waitFor(() => expect(counted()).toContain('1 of 3 seen'));
		}
	);

	it('offers the Shelf, by its new name and marked, to count and to move to', async () => {
		server({ shelfName: 'Garage rack' });
		render(Page);
		const pick = await screen.findByLabelText('Location');
		await waitFor(() =>
			expect(within(pick).getByRole('option', { name: 'Garage rack (the Shelf)' })).toBeTruthy()
		);
		await start();
		await fireEvent.click(screen.getByRole('button', { name: 'Finish' }));
		const missing = await screen.findByRole('region', { name: 'Not seen' });
		const row = within(missing).getByText('Red').closest('li') as HTMLElement;
		const to = within(row).getByRole('combobox');
		expect(within(to).getByRole('option', { name: 'Garage rack (the Shelf)' })).toBeTruthy();
	});

	it("doesn't mark a Shelf whose name says so already", async () => {
		server();
		render(Page);
		const pick = await screen.findByLabelText('Location');
		await waitFor(() =>
			expect(within(pick).getByRole('option', { name: 'The Shelf' })).toBeTruthy()
		);
	});

	it('takes a tag read twice once, and says nothing is seen when the check fails', async () => {
		const asked = server({ failCheck: blue.id });
		render(Page);
		await start();
		takeScan(FAR);
		takeScan(FAR);
		const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
		await new Promise((r) => setTimeout(r, 20));
		expect(within(found).getAllByText('Green')).toHaveLength(1);
		expect(asked.filter((a) => a.path === `/spools/${FAR}`)).toHaveLength(1);

		takeScan(blue.id);
		expect((await screen.findByRole('alert')).textContent).toBeTruthy();
		expect(screen.queryByText('Blue seen.')).toBeNull();
		expect(counted()).toContain('0 of 2 seen');
	});

	it('asks before a typed weight uses the spool up', async () => {
		const asked = server({ wouldEmpty: true });
		render(Page);
		await start();
		const row = screen.getByText('Red').closest('li') as HTMLElement;
		await fireEvent.click(within(row).getByRole('button', { name: 'Mark Red seen' }));
		await fireEvent.click(await within(row).findByRole('button', { name: 'Add weight' }));
		await fireEvent.input(within(row).getByLabelText('Grams left'), { target: { value: '0' } });
		await fireEvent.click(within(row).getByRole('button', { name: 'Save' }));
		await within(row).findByText(/Save it anyway and mark the spool used up\?/);
		const sent = () =>
			asked.filter((a) => a.path === `/spools/${red.id}/checked` && a.body).map((a) => a.body);
		expect(sent()).toContainEqual({ remaining_g: 0, allow_empty: false });
		await fireEvent.click(within(row).getByRole('button', { name: 'Use the spool up' }));
		await waitFor(() => expect(sent()).toContainEqual({ remaining_g: 0, allow_empty: true }));
	});

	it('carries on after leaving the page, and can start over', async () => {
		sessionStorage.setItem(
			'rollcall.stocktake',
			JSON.stringify({
				locationId: BOX,
				startedAt: hoursAgo(1),
				step: 'count',
				seen: [],
				elsewhere: [FAR]
			})
		);
		const checked = { ...red, last_checked_at: hoursAgo(0.5) };
		const older = { ...blue, last_checked_at: hoursAgo(2) };
		server({ expected: [checked, older] });
		render(Page);
		await screen.findByText(/Carrying on from earlier/);
		await waitFor(() => expect(counted()).toContain('1 of 2 seen'));
		const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
		expect(within(found).getByText('Green')).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: 'Start over' }));
		await screen.findByLabelText('Location');
		expect(sessionStorage.getItem('rollcall.stocktake')).toBeNull();
	});

	it("opens a summary row's spool in a new tab, and moves only once a place is picked", async () => {
		const asked = server();
		render(Page);
		await start();
		await fireEvent.click(screen.getByRole('button', { name: 'Finish' }));
		const missing = await screen.findByRole('region', { name: 'Not seen' });
		const link = within(missing).getByText('Red').closest('a') as HTMLAnchorElement;
		expect(link.getAttribute('target')).toBe('_blank');
		const move = within(missing).getByRole('button', { name: 'Move Red' }) as HTMLButtonElement;
		expect(move.disabled).toBe(true);
		await fireEvent.change(within(missing).getByLabelText('Move Red to'), {
			target: { value: SHELF }
		});
		await fireEvent.click(move);
		await waitFor(() => {
			const sent = asked.find((a) => a.path === `/spools/${red.id}/move`);
			expect(sent?.body).toEqual({ location_id: SHELF });
		});
	});

	/** A stocktake of the dry box left unfinished, started `hours` ago. */
	function keptDryBox(hours = 1) {
		sessionStorage.setItem(
			'rollcall.stocktake',
			JSON.stringify({
				locationId: BOX,
				startedAt: hoursAgo(hours),
				step: 'count',
				seen: [red.id],
				elsewhere: []
			})
		);
	}

	it('asks before an unfinished stocktake takes the place of another location', async () => {
		keptDryBox();
		address.url = new URL(`http://rollcall.test/spools/stocktake?location_id=${SHELF}`);
		const asked = server();
		render(Page);
		await screen.findByText(/A stocktake of Dry box from .* isn't finished/);
		// Nothing loaded until you choose.
		expect(asked.some((a) => a.path.startsWith('/spools?'))).toBe(false);

		await fireEvent.click(screen.getByRole('button', { name: 'Start The Shelf' }));
		await waitFor(() =>
			expect(asked.some((a) => a.path.startsWith(`/spools?location_id=${SHELF}`))).toBe(true)
		);
		await screen.findByText('Stocktake: The Shelf');
		await waitFor(() =>
			expect(JSON.parse(sessionStorage.getItem('rollcall.stocktake') ?? '{}').locationId).toBe(
				SHELF
			)
		);
	});

	it('carries on with the unfinished one when asked to', async () => {
		keptDryBox();
		address.url = new URL(`http://rollcall.test/spools/stocktake?location_id=${SHELF}`);
		const asked = server();
		render(Page);
		await fireEvent.click(await screen.findByRole('button', { name: 'Carry on with Dry box' }));
		await screen.findByText(/Carrying on from earlier/);
		expect(asked.some((a) => a.path.startsWith(`/spools?location_id=${BOX}`))).toBe(true);
		await waitFor(() => expect(counted()).toContain('1 of 2 seen'));
	});

	it('carries on by itself when the address names the same location', async () => {
		keptDryBox();
		address.url = new URL(`http://rollcall.test/spools/stocktake?location_id=${BOX}`);
		server();
		render(Page);
		await screen.findByText(/Carrying on from earlier/);
	});

	it('forgets a stocktake left for more than 12 hours', async () => {
		keptDryBox(13);
		const asked = server();
		render(Page);
		await screen.findByLabelText('Location');
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByText(/Carrying on from earlier/)).toBeNull();
		expect(asked.some((a) => a.path.startsWith('/spools?'))).toBe(false);
		expect(sessionStorage.getItem('rollcall.stocktake')).toBeNull();
	});
	describe('with the camera kept open', () => {
		// The scans are handed to the page with takeScan(), as the app's scan
		// dialog does with what the camera reads: jsdom has no camera, so the
		// camera's own read loop (and its 3 s repeat rule) isn't run here.
		async function openCamera() {
			await fireEvent.click(screen.getByRole('button', { name: 'Scan' }));
			const camera = screen.getByRole('dialog', { name: 'Scan with the camera' });
			expect((camera as HTMLDialogElement).open).toBe(true);
			return camera;
		}
		/** The dialog's result lines: polite for results, assertive for errors. */
		const lines = (camera: HTMLElement) => ({
			said: camera.querySelector('[aria-live="polite"]') as HTMLElement,
			error: camera.querySelector('[aria-live="assertive"]') as HTMLElement
		});

		it('shows what each scan found in the camera view, errors in red and read out at once', async () => {
			server({ failCheck: blue.id });
			render(Page);
			await start();
			const camera = await openCamera();
			const { said, error } = lines(camera);

			takeScan(FAR);
			await waitFor(() => expect(said.textContent).toBe('Green: Rollcall has it at The Shelf.'));
			takeScan(red.id);
			await waitFor(() => expect(said.textContent).toBe('Red seen.'));
			takeScan('nothing-of-mine');
			await waitFor(() => expect(said.textContent).toBe("That code isn't one of your spools."));
			takeScan(blue.id);
			await waitFor(() => expect(error.textContent).toMatch(/Something went wrong/));
			expect(error.className).toContain('text-red');
			expect(said.textContent).toBe('');
		});

		it('shows a later result in place of an earlier error', async () => {
			server({ failCheck: blue.id });
			render(Page);
			await start();
			const { said, error } = lines(await openCamera());

			takeScan(blue.id);
			await waitFor(() => expect(error.textContent).toMatch(/Something went wrong/));
			// A spool kept elsewhere, then an unknown code: neither clears the error by itself.
			takeScan(FAR);
			await waitFor(() => expect(said.textContent).toBe('Green: Rollcall has it at The Shelf.'));
			expect(error.textContent).toBe('');
			takeScan(blue.id);
			await waitFor(() => expect(error.textContent).toMatch(/Something went wrong/));
			takeScan('nothing-of-mine');
			await waitFor(() => expect(said.textContent).toBe("That code isn't one of your spools."));
			expect(error.textContent).toBe('');
		});

		it('says which spool a scan the page passes over was, and announces each result afresh', async () => {
			server();
			render(Page);
			await start();
			const { said } = lines(await openCamera());

			takeScan(red.id);
			await waitFor(() => expect(said.textContent).toBe('Red seen.'));
			takeScan(blue.id);
			await waitFor(() => expect(said.textContent).toBe('Blue seen.'));
			takeScan(red.id);
			await waitFor(() => expect(said.textContent).toBe('Red: seen already.'));
			takeScan(FAR);
			await waitFor(() => expect(said.textContent).toContain('Green: Rollcall has it'));
			takeScan(FAR);
			await waitFor(() =>
				expect(said.textContent).toBe('Green: listed under Found here, kept elsewhere.')
			);

			// The same words twice: the line empties in between, so it's read out again.
			const seenTexts: string[] = [];
			new MutationObserver(() => seenTexts.push(said.textContent ?? '')).observe(said, {
				childList: true,
				characterData: true,
				subtree: true
			});
			takeScan('nothing-of-mine');
			await waitFor(() => expect(said.textContent).toBe("That code isn't one of your spools."));
			takeScan('nothing-else');
			await waitFor(() =>
				expect(seenTexts.filter((t) => t === "That code isn't one of your spools.")).toHaveLength(2)
			);
			expect(seenTexts).toContain('');
		});

		it('opens without a note from before, keeping the line for the first result', async () => {
			server();
			render(Page);
			await start();
			takeScan('nothing-of-mine');
			await screen.findByText("That code isn't one of your spools.");
			const camera = await openCamera();
			const { said } = lines(camera);
			expect(said.textContent).toBe('');
			// The line has its height before anything is said.
			expect(said.parentElement?.className).toContain('min-h-5');

			takeScan(red.id);
			await waitFor(() => expect(said.textContent).toBe('Red seen.'));
		});
	});

	describe('with locations shared by another account', () => {
		const SHED = '0198c2d0-0000-7000-8000-00000000005e';
		const LOFT = '0198c2d0-0000-7000-8000-00000000001f';
		const shared = [
			location(SHED, 'Shed', { access: 'edit', owner_username: 'bob' }),
			location(LOFT, 'Loft', { access: 'view', owner_username: 'bob' })
		];

		it('offers the ones shared to edit, not the ones shared to view', async () => {
			server({ places: shared });
			render(Page);
			const pick = await screen.findByLabelText('Location');
			await waitFor(() =>
				expect(within(pick).getByRole('option', { name: 'Shed (bob)' })).toBeTruthy()
			);
			expect(within(pick).queryByRole('option', { name: /Loft/ })).toBeNull();
		});

		it('does not start one for a view-only location named in the address', async () => {
			address.url = new URL(`http://rollcall.test/spools/stocktake?location_id=${LOFT}`);
			server({ places: shared });
			render(Page);
			const pick = await screen.findByLabelText('Location');
			await waitFor(() =>
				expect(within(pick).getByRole('option', { name: 'Shed (bob)' })).toBeTruthy()
			);
			await waitFor(() =>
				expect((screen.getByRole('button', { name: 'Start' }) as HTMLButtonElement).disabled).toBe(
					true
				)
			);
		});

		it('counts spools in a location shared to edit', async () => {
			const lent = makeSpool({
				id: '0198c2d0-0000-7000-8000-0000000000b1',
				color_name: 'Lent',
				location_id: SHED,
				location_name: 'Shed',
				access: 'edit',
				owner_username: 'bob'
			});
			const asked = server({ places: shared, expected: [lent], more: [lent] });
			render(Page);
			const pick = await screen.findByLabelText('Location');
			await waitFor(() =>
				expect(within(pick).getByRole('option', { name: 'Shed (bob)' })).toBeTruthy()
			);
			await fireEvent.change(pick, { target: { value: SHED } });
			await fireEvent.click(screen.getByRole('button', { name: 'Start' }));
			await fireEvent.click(await screen.findByRole('button', { name: 'Mark Lent seen' }));
			await waitFor(() =>
				expect(
					asked.some((a) => a.method === 'POST' && a.path === `/spools/${lent.id}/checked`)
				).toBe(true)
			);
		});

		it("won't move here a spool found that is only shared to view", async () => {
			const borrowed = makeSpool({
				id: '0198c2d0-0000-7000-8000-0000000000b2',
				color_name: 'Borrowed',
				location_id: LOFT,
				location_name: 'Loft',
				access: 'view',
				owner_username: 'bob'
			});
			server({ places: shared, more: [borrowed] });
			render(Page);
			await start();
			takeScan(borrowed.id);
			const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
			expect(found.textContent).toContain('Rollcall has it at Loft');
			const move = within(found).getByRole('button', { name: 'Move it here' }) as HTMLButtonElement;
			expect(move.disabled).toBe(true);
		});
	});

	it('sends a scale reading, spool and all, for a spool whose empty weight is known', async () => {
		const weighed = { ...red, tare_weight_g: 250 };
		const asked = server({ expected: [weighed, blue], more: [weighed] });
		render(Page);
		await start();
		const row = screen.getByText('Red').closest('li') as HTMLElement;
		await fireEvent.click(within(row).getByRole('button', { name: 'Mark Red seen' }));
		await fireEvent.click(await within(row).findByRole('button', { name: 'Add weight' }));
		await fireEvent.input(within(row).getByLabelText('Scale reading (g)'), {
			target: { value: '950' }
		});
		await fireEvent.click(within(row).getByRole('button', { name: 'Save' }));
		await waitFor(() =>
			expect(
				asked.filter((a) => a.path === `/spools/${red.id}/checked` && a.body).map((a) => a.body)
			).toContainEqual({ gross_reading_g: 950, allow_empty: false })
		);
		// Saved, the form closes.
		await waitFor(() => expect(within(row).queryByLabelText('Scale reading (g)')).toBeNull());
	});

	describe('with an NFC reader', () => {
		/** Web NFC with one reader a test can tap tags on. */
		function nfc() {
			const on: Record<string, ((e: unknown) => void)[]> = {};
			vi.stubGlobal(
				'NDEFReader',
				class {
					addEventListener(type: string, fn: (e: unknown) => void) {
						(on[type] ??= []).push(fn);
					}
					async scan() {}
				}
			);
			return {
				tap: (serialNumber: string, records: unknown[] = []) =>
					on.reading?.forEach((fn) => fn({ serialNumber, message: { records } }))
			};
		}
		const url = (text: string) => ({
			recordType: 'url',
			data: new DataView(new TextEncoder().encode(text).buffer)
		});

		it('marks a spool seen from its tag, and goes on reading for the next one', async () => {
			const reader = nfc();
			const asked = server({ tags: { '04A23B': blue.id } });
			render(Page);
			await start();
			await fireEvent.click(screen.getByRole('button', { name: /scan tag/i }));

			// A tag that holds the spool's page, and one linked by its serial number.
			reader.tap('', [url(`${window.location.origin}/spools/${red.id}`)]);
			await waitFor(() => expect(counted()).toContain('1 of 2 seen'));
			reader.tap('04:a2:3b');
			await waitFor(() => expect(counted()).toContain('2 of 2 seen'));
			expect(asked.some((a) => a.path === '/spools/by-tag/04A23B')).toBe(true);
			expect(
				asked.some((a) => a.method === 'POST' && a.path === `/spools/${blue.id}/checked`)
			).toBe(true);
			// It stays on the page, ready for the next tag.
			expect(screen.getByText(/Hold the next tag to your phone/)).toBeTruthy();
		});

		it("offers to move a spool whose tag is read here, and says a location's tag isn't one", async () => {
			const reader = nfc();
			server();
			render(Page);
			await start();
			await fireEvent.click(screen.getByRole('button', { name: /scan tag/i }));

			reader.tap('', [url(`${window.location.origin}/?location_id=${SHELF}`)]);
			await waitFor(() =>
				expect(screen.getAllByText("That's a location's tag. Scan the spools' tags.")).toBeTruthy()
			);

			reader.tap('', [url(`${window.location.origin}/spools/${FAR}`)]);
			const found = await screen.findByRole('region', { name: 'Found here, kept elsewhere' });
			expect(within(found).getByText('Green')).toBeTruthy();
		});
	});
});
