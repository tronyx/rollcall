<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import NfcLocationWrite from '#lib/components/NfcLocationWrite.svelte';
	import LocationHumidity from '#lib/components/LocationHumidity.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Location,
		LocationHumidity as LatestHumidity,
		LocationKind,
		LocationShare,
		NewLocation,
		ShareAccess
	} from '#lib/api/types.ts';
	import { canWrite, session } from '#lib/state/session.svelte.ts';
	import ShareAllLocations from '#lib/components/ShareAllLocations.svelte';
	import { heldNote, inTreeOrder, shelfNote, withInsides } from '#lib/util/locations.ts';
	import Help from './Help.svelte';
	import { resolve } from '$app/paths';
	const uid = $props.id();

	let { locations = $bindable() }: { locations: Location[] } = $props();

	// The newest humidity reading of each location that has one.
	let humidity = $state<Record<string, LatestHumidity>>({});
	async function loadHumidity() {
		try {
			humidity = Object.fromEntries((await api.locationsHumidity()).map((h) => [h.location_id, h]));
		} catch {
			// The list works without the readings.
		}
	}
	loadHumidity();

	const kinds: { value: LocationKind; label: string }[] = [
		{ value: 'dry_box', label: 'Dry box' },
		{ value: 'ams_slot', label: 'AMS slot' },
		{ value: 'printer', label: 'Printer' },
		{ value: 'dryer', label: 'Dryer' },
		{ value: 'shelf', label: 'Shelf' },
		{ value: 'other', label: 'Other' }
	];
	const kindLabel = (k: LocationKind) => kinds.find((x) => x.value === k)?.label ?? k;

	const empty = (): NewLocation => ({
		name: '',
		kind: 'dry_box',
		description: '',
		sort_order: 0,
		parent_id: null,
		capacity: null
	});
	// `null` = closed, 'new' = adding, otherwise the id being edited.
	let editingId = $state<string | null>(null);
	let form = $state<NewLocation>(empty());
	const MAX_BATCH = 100;
	// Adding several: "Dry box 1", "Dry box 2" and so on.
	let count = $state(1);
	let start = $state(1);
	const many = $derived(editingId === 'new' && Number(count) > 1);
	const preview = $derived.by(() => {
		const name = form.name.trim() || 'Name';
		const from = Number(start) || 0;
		const n = Math.min(Number(count) || 1, MAX_BATCH);
		return n === 2
			? `${name} ${from} and ${name} ${from + 1}`
			: `${name} ${from} to ${name} ${from + n - 1}`;
	});
	let confirmId = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	// The location form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editingId !== null && changed({ form, count, start }, opened), 'the location');

	function startAdd() {
		form = empty();
		count = 1;
		start = 1;
		editingId = 'new';
		error = null;
		opened = $state.snapshot({ form, count, start });
	}

	function startEdit(l: Location) {
		form = {
			name: l.name,
			kind: l.kind,
			description: l.description ?? '',
			sort_order: l.sort_order,
			parent_id: l.parent_id,
			capacity: l.capacity
		};
		editingId = l.id;
		error = null;
		opened = $state.snapshot({ form, count, start });
	}

	const sorted = (list: Location[]) =>
		[...list].sort(
			(a, b) =>
				Number(a.access !== 'owner') - Number(b.access !== 'owner') ||
				(a.owner_username ?? '').localeCompare(b.owner_username ?? '') ||
				a.sort_order - b.sort_order ||
				a.name.localeCompare(b.name)
		);
	const own = $derived(locations.filter((l) => l.access === 'owner'));
	const ownIds = $derived(new Set(own.map((l) => l.id)));
	// What a location sits in, as the list shows it: a parent that isn't yours counts as none.
	const parentOf = (l: Location) => (l.parent_id && ownIds.has(l.parent_id) ? l.parent_id : null);
	const lastOrder = (parent: string | null) =>
		Math.max(0, ...own.filter((l) => parentOf(l) === parent).map((l) => l.sort_order));
	const tree = $derived(inTreeOrder(own));
	// Where the one being edited can go: not inside itself.
	const parents = $derived.by(() => {
		const editing = own.find((l) => l.id === editingId);
		const out = editing ? withInsides(editing, own) : new Set<string>();
		return tree.filter((t) => !out.has(t.location.id));
	});
	const shared = $derived(locations.filter((l) => l.access !== 'owner'));
	// The Shelf stays at the top and of its kind; the API refuses otherwise.
	const editingShelf = $derived(own.find((l) => l.id === editingId && l.is_shelf));
	const SHELF_STAYS = "The Shelf stays at the top, of the shelf kind: it's where new spools go.";

	// The location whose sharing panel is open, and its shares.
	let sharingId = $state<string | null>(null);
	let shares = $state<LocationShare[]>([]);
	let shareName = $state('');
	let shareAccess = $state<ShareAccess>('view');
	unsaved(() => sharingId !== null && !!shareName.trim(), 'the share');

	// A view-only account only ever views, whatever was shared with it.
	const accessLabel = (a: string) => (a === 'edit' && canWrite() ? 'Can edit and add' : 'Can view');

	function setCount(id: string, n: number) {
		locations = locations.map((l) => (l.id === id ? { ...l, share_count: n } : l));
	}

	async function openSharing(id: string) {
		if (sharingId === id) {
			sharingId = null;
			return;
		}
		error = null;
		shareName = '';
		shareAccess = 'view';
		try {
			shares = await api.locationShares(id);
			sharingId = id;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not load the sharing.';
		}
	}

	async function addShare(e: SubmitEvent, id: string) {
		e.preventDefault();
		if (!shareName.trim()) return;
		await changeShare(id, shareName, shareAccess);
		shareName = '';
	}

	async function changeShare(id: string, username: string, access: ShareAccess) {
		busy = true;
		error = null;
		try {
			shares = await api.shareLocation(id, username.trim(), access);
			setCount(id, shares.length);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not share the location.';
		} finally {
			busy = false;
		}
	}

	async function removeShare(id: string, userId: string) {
		busy = true;
		error = null;
		try {
			await api.unshareLocation(id, userId);
			if (userId === session.user?.id) {
				locations = locations.filter((l) => l.id !== id);
			} else {
				shares = shares.filter((s) => s.user_id !== userId);
				setCount(id, shares.length);
			}
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not stop sharing.';
		} finally {
			busy = false;
		}
	}

	// Dragging a location by its handle moves it among the ones beside it
	// (the same parent); what's inside it comes along. The arrow keys on
	// the handle do the same, one place at a time.
	let dragId = $state<string | null>(null);
	let dragStart = '';
	let listEl = $state<HTMLUListElement>();
	const siblings = (l: Location) =>
		tree.map((t) => t.location).filter((o) => parentOf(o) === parentOf(l));

	/** Puts `l` at `index` among its siblings, here only, until it's saved. */
	function place(l: Location, index: number) {
		const row = siblings(l).filter((o) => o.id !== l.id);
		row.splice(Math.max(0, Math.min(index, row.length)), 0, l);
		const order = new Map(row.map((o, i) => [o.id, i + 1]));
		locations = sorted(
			locations.map((o) => (order.has(o.id) ? { ...o, sort_order: order.get(o.id)! } : o))
		);
	}

	async function saveOrder(l: Location) {
		const ids = siblings(l).map((o) => o.id);
		if (ids.join() === dragStart) return;
		busy = true;
		error = null;
		try {
			locations = await api.orderLocations(ids);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the order.';
			locations = await api.locations().catch(() => locations);
		} finally {
			busy = false;
		}
	}

	function grab(e: PointerEvent, l: Location) {
		if (busy || e.button !== 0) return;
		e.preventDefault();
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		dragId = l.id;
		dragStart = siblings(l)
			.map((o) => o.id)
			.join();
	}

	function drag(e: PointerEvent) {
		const l = own.find((o) => o.id === dragId);
		if (!l || !listEl) return;
		// The place whose middle the pointer is above, among the siblings.
		const others = siblings(l).filter((o) => o.id !== l.id);
		let index = others.length;
		for (const [i, o] of others.entries()) {
			const el = listEl.querySelector<HTMLElement>(`[data-loc="${o.id}"]`);
			if (!el) continue;
			const r = el.getBoundingClientRect();
			if (e.clientY < r.top + Math.min(r.height, 48) / 2) {
				index = i;
				break;
			}
		}
		if (siblings(l).findIndex((o) => o.id === l.id) !== index) place(l, index);
	}

	async function drop() {
		const l = own.find((o) => o.id === dragId);
		dragId = null;
		if (l) await saveOrder(l);
	}

	async function nudge(e: KeyboardEvent, l: Location) {
		const step = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
		if (!step || busy) return;
		e.preventDefault();
		const row = siblings(l);
		const at = row.findIndex((o) => o.id === l.id);
		if (at + step < 0 || at + step >= row.length) return;
		dragStart = row.map((o) => o.id).join();
		place(l, at + step);
		await saveOrder(l);
		// Keep the keyboard on the same handle after the list redraws.
		requestAnimationFrame(() =>
			listEl?.querySelector<HTMLElement>(`[data-loc="${l.id}"] [data-handle]`)?.focus()
		);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		const parent = form.parent_id || null;
		const moved = editingId === 'new' || own.find((l) => l.id === editingId)?.parent_id !== parent;
		const body = {
			...form,
			name: form.name.trim(),
			description: form.description?.trim() || null,
			// A new location, or one moved somewhere else, goes last there; drag it to move it up.
			sort_order: moved ? lastOrder(parent) + 1 : Number(form.sort_order) || 0,
			parent_id: form.parent_id || null,
			capacity: form.capacity ? Number(form.capacity) : null
		};
		try {
			if (many) {
				const created = await api.createLocations({
					...body,
					count: Math.min(Number(count), MAX_BATCH),
					start: Number(start) || 0
				});
				locations = sorted([...locations, ...created]);
			} else if (editingId === 'new') {
				const created = await api.createLocation(body);
				locations = sorted([...locations, created]);
			} else if (editingId) {
				const updated = await api.updateLocation(editingId, body);
				locations = sorted(locations.map((l) => (l.id === updated.id ? updated : l)));
			}
			editingId = null;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 409
					? many
						? 'You already have locations with all of those names.'
						: `There's already a location called "${body.name}".`
					: err instanceof ApiError
						? err.message
						: 'Could not save the location.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteLocation(id);
			// What was inside moved up a level.
			locations = await api.locations().catch(() => locations.filter((l) => l.id !== id));
			confirmId = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the location.';
		} finally {
			busy = false;
		}
	}
</script>

{#snippet editor()}
	<form onsubmit={save} class="grid grid-cols-2 gap-3 py-3 sm:grid-cols-3">
		<label class="col-span-2 sm:col-span-2">
			<span class="field-label">Name *</span>
			<input type="text" bind:value={form.name} class="field w-full mt-1" required />
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-locations-kind" class="field-label">Kind</label>
				<Help id="locations.kind" label="Kind" />
			</span>
			<select
				id="{uid}-locations-kind"
				bind:value={form.kind}
				class="field w-full mt-1"
				disabled={editingShelf?.kind === 'shelf'}
				title={editingShelf?.kind === 'shelf' ? SHELF_STAYS : undefined}
			>
				{#each kinds as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
			</select>
		</div>
		<label class="col-span-2 sm:col-span-2">
			<span class="field-label">Inside</span>
			<select
				bind:value={form.parent_id}
				class="field w-full mt-1"
				disabled={!!editingShelf && !editingShelf.parent_id}
				title={editingShelf && !editingShelf.parent_id ? SHELF_STAYS : undefined}
			>
				<option value={null}>Nothing (top level)</option>
				{#each parents as p (p.location.id)}
					<option value={p.location.id}>
						{'\u00a0\u00a0'.repeat(p.depth)}{p.location.name}{shelfNote(p.location)}
					</option>
				{/each}
			</select>
		</label>
		<div class="col-span-2 sm:col-span-1">
			<span class="flex items-center gap-1">
				<label for="{uid}-locations-holds" class="field-label">Holds</label>
				<Help id="locations.holds" label="Holds" />
			</span>
			<input
				id="{uid}-locations-holds"
				type="number"
				inputmode="numeric"
				min="1"
				step="1"
				placeholder="Spools"
				bind:value={form.capacity}
				class="field w-full mt-1"
			/>
		</div>
		{#if editingId === 'new'}
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-locations-howMany" class="field-label">How many</label>
					<Help id="locations.howMany" label="How many" />
				</span>
				<input
					id="{uid}-locations-howMany"
					type="number"
					inputmode="numeric"
					min="1"
					max={MAX_BATCH}
					step="1"
					bind:value={count}
					class="field w-full mt-1"
				/>
			</div>
			{#if many}
				<label>
					<span class="field-label">Start at</span>
					<input
						type="number"
						inputmode="numeric"
						min="0"
						step="1"
						bind:value={start}
						class="field w-full mt-1"
					/>
				</label>
				<p class="col-span-2 -mt-1 text-xs text-slate-500 sm:col-span-3 dark:text-slate-400">
					Adds {preview}, alike otherwise. Names you already have are skipped.
				</p>
			{/if}
		{/if}
		<label class="col-span-2 sm:col-span-3">
			<span class="field-label">Description</span>
			<input type="text" bind:value={form.description} class="field w-full mt-1" />
		</label>
		<div class="col-span-2 flex justify-end gap-2 sm:col-span-3">
			<button
				type="button"
				onclick={() => (editingId = null)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={busy} class="btn-primary">
				{many ? `Add ${Math.min(Number(count), MAX_BATCH)}` : editingId === 'new' ? 'Add' : 'Save'}
			</button>
		</div>
	</form>
{/snippet}

<div class="mb-1 flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Locations</h2>
	{#if editingId !== 'new'}
		<button type="button" class="btn-add" onclick={startAdd}>+ Add location</button>
	{/if}
</div>
<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
	Where your spools live: dry boxes, AMS slots, shelves. Put one inside another, such as a dry box
	on a shelf, and say how many spools it holds to see the free spots. Drag one by its handle to move
	it up or down among the ones beside it (or focus the handle and use the arrow keys).
</p>

{#if editingId === 'new'}{@render editor()}{/if}

{#if own.length === 0 && editingId !== 'new'}
	<p class="py-2 text-sm text-slate-500 dark:text-slate-400">No locations yet.</p>
{/if}
<ul class="divide-y divide-slate-100 dark:divide-line-soft" bind:this={listEl}>
	{#each tree as { location: l, depth } (l.id)}
		<li
			style:padding-left="{depth * 1.25}rem"
			data-loc={l.id}
			class={dragId === l.id ? 'rounded-lg bg-accent-50 dark:bg-accent-950/40' : ''}
		>
			{#if editingId === l.id}
				{@render editor()}
			{:else}
				<div class="flex items-center gap-3 py-2 text-sm">
					{#if siblings(l).length > 1}
						<button
							type="button"
							data-handle
							class="-ml-1 flex size-8 shrink-0 cursor-grab touch-none items-center justify-center rounded-md text-slate-500 hover:bg-slate-100 hover:text-slate-600 active:cursor-grabbing dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-300"
							aria-label="Move {l.name}: drag, or use the up and down arrow keys"
							title="Drag to move"
							disabled={busy && dragId !== l.id}
							onpointerdown={(e) => grab(e, l)}
							onpointermove={drag}
							onpointerup={drop}
							onpointercancel={drop}
							onkeydown={(e) => nudge(e, l)}
						>
							<svg viewBox="0 0 24 24" class="size-4" fill="currentColor" aria-hidden="true">
								<circle cx="9" cy="6" r="1.6" /><circle cx="15" cy="6" r="1.6" />
								<circle cx="9" cy="12" r="1.6" /><circle cx="15" cy="12" r="1.6" />
								<circle cx="9" cy="18" r="1.6" /><circle cx="15" cy="18" r="1.6" />
							</svg>
						</button>
					{:else}
						<span class="-ml-1 size-8 shrink-0" aria-hidden="true"></span>
					{/if}
					<div class="min-w-0 flex-1">
						<p class="font-medium">
							{#if depth}<span class="text-slate-500 dark:text-slate-400" aria-hidden="true">
									└
								</span>{/if}
							{l.name}
							<!-- Renamed, it's still the one that can't be deleted. -->
							{#if shelfNote(l)}<span
									class="ml-1 rounded-full bg-slate-100 px-2 py-0.5 align-middle text-xs font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300"
								>
									the Shelf
								</span>{/if}
						</p>
						<p class="truncate text-xs text-slate-500 dark:text-slate-400">
							{kindLabel(l.kind)}{heldNote(l) ? ` · ${heldNote(l)}` : ''}{l.description
								? ` · ${l.description}`
								: ''}
						</p>
						<LocationHumidity location={l} latest={humidity[l.id]} onchanged={loadHumidity} />
					</div>
					{#if confirmId === l.id}
						<ConfirmInline
							message="Delete {l.name}? Spools here lose their location, and locations inside it move up a level."
							{busy}
							onconfirm={() => remove(l.id)}
							oncancel={() => (confirmId = null)}
						/>
					{:else}
						<button
							type="button"
							class="link-action"
							aria-expanded={sharingId === l.id}
							onclick={() => openSharing(l.id)}
						>
							{l.share_count ? `Shared (${l.share_count})` : 'Share'}
						</button>
						<a
							href="{resolve('/spools/stocktake')}?location_id={l.id}"
							class="link-action"
							data-write
							aria-label="Stocktake of {l.name}"
						>
							Stocktake
						</a>
						<NfcLocationWrite id={l.id} name={l.name} class="link-action" />
						<button type="button" class="link-action" onclick={() => startEdit(l)}>Edit</button>
						<button
							type="button"
							class="text-sm text-slate-500 dark:text-slate-400 hover:text-red-600 disabled:opacity-50 disabled:hover:text-slate-500"
							aria-label="Delete {l.name}"
							disabled={l.is_shelf}
							title={l.is_shelf
								? "The Shelf can't be deleted: it's where new spools and spools out of a printer go."
								: undefined}
							onclick={() => (confirmId = l.id)}
						>
							Delete
						</button>
					{/if}
				</div>
				{#if sharingId === l.id}
					<div class="mb-3 space-y-2 rounded-xl bg-slate-50 p-3 text-sm dark:bg-slate-800/50">
						<p class="text-xs text-slate-500 dark:text-slate-400">
							People you share {l.name} with see its spools. With edit access they can also change them
							and add spools here, which stay yours.
						</p>
						{#each shares as sh (sh.user_id)}
							<div class="flex flex-wrap items-center gap-2">
								<span class="min-w-0 flex-1 font-medium">{sh.username}</span>
								<select
									value={sh.access}
									disabled={busy}
									aria-label="Access for {sh.username}"
									onchange={(e) =>
										changeShare(l.id, sh.username, e.currentTarget.value as ShareAccess)}
									class="rounded-lg border-0 bg-white px-2 py-1 text-sm ring-1 ring-line-strong dark:bg-slate-800"
								>
									<option value="view">Can view</option>
									<option value="edit">Can edit and add</option>
								</select>
								<button
									type="button"
									class="text-sm text-slate-500 dark:text-slate-400 hover:text-red-600"
									disabled={busy}
									onclick={() => removeShare(l.id, sh.user_id)}
								>
									Remove
								</button>
							</div>
						{/each}
						<form onsubmit={(e) => addShare(e, l.id)} class="flex flex-wrap items-end gap-2">
							<label class="min-w-0 flex-1">
								<span class="field-label">Username</span>
								<input
									type="text"
									bind:value={shareName}
									autocapitalize="none"
									spellcheck="false"
									class="field w-full mt-1"
								/>
							</label>
							<select bind:value={shareAccess} aria-label="Access" class="field w-full w-auto">
								<option value="view">Can view</option>
								<option value="edit">Can edit and add</option>
							</select>
							<button type="submit" disabled={busy || !shareName.trim()} class="btn-primary">
								Share
							</button>
						</form>
					</div>
				{/if}
			{/if}
		</li>
	{/each}
</ul>
<ShareAllLocations
	count={own.length}
	onchange={async () => {
		sharingId = null;
		locations = await api.locations();
	}}
/>
{#if shared.length}
	<h3 class="mt-4 mb-1 text-sm font-semibold">Shared with you</h3>
	<ul class="divide-y divide-slate-100 dark:divide-line-soft">
		{#each shared as l (l.id)}
			<li class="flex items-center gap-3 py-2 text-sm">
				<div class="min-w-0 flex-1">
					<p class="font-medium">{l.name}</p>
					<p class="truncate text-xs text-slate-500 dark:text-slate-400">
						{l.owner_username}'s · {accessLabel(l.access)}
					</p>
				</div>
				<button
					type="button"
					class="text-sm text-slate-500 dark:text-slate-400 hover:text-red-600"
					disabled={busy}
					onclick={() => session.user && removeShare(l.id, session.user.id)}
				>
					Leave
				</button>
			</li>
		{/each}
	</ul>
{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
