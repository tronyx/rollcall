<script lang="ts">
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
	import { inTreeOrder, withInsides } from '#lib/util/locations.ts';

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

	function startAdd() {
		form = empty();
		form.sort_order = (locations.at(-1)?.sort_order ?? 0) + 1;
		count = 1;
		start = 1;
		editingId = 'new';
		error = null;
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
	const tree = $derived(inTreeOrder(own));
	// Where the one being edited can go: not inside itself.
	const parents = $derived.by(() => {
		const editing = own.find((l) => l.id === editingId);
		const out = editing ? withInsides(editing, own) : new Set<string>();
		return tree.filter((t) => !out.has(t.location.id));
	});
	const held = (l: Location) =>
		l.capacity == null
			? l.spools_here
				? `${l.spools_here} ${l.spools_here === 1 ? 'spool' : 'spools'}`
				: ''
			: `${l.spools_here} of ${l.capacity} spools${l.spools_here >= l.capacity ? ' · full' : ''}`;
	const shared = $derived(locations.filter((l) => l.access !== 'owner'));

	// The location whose sharing panel is open, and its shares.
	let sharingId = $state<string | null>(null);
	let shares = $state<LocationShare[]>([]);
	let shareName = $state('');
	let shareAccess = $state<ShareAccess>('view');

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

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		const body = {
			...form,
			name: form.name.trim(),
			description: form.description?.trim() || null,
			sort_order: Number(form.sort_order) || 0,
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

	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const link = 'text-sm font-semibold text-orange-700 dark:text-orange-400';
</script>

{#snippet editor()}
	<form onsubmit={save} class="grid grid-cols-2 gap-3 py-3 sm:grid-cols-[2fr_1fr_5rem]">
		<label class="col-span-2 sm:col-span-1">
			<span class={label}>Name *</span>
			<input type="text" bind:value={form.name} class="{input} mt-1" required />
		</label>
		<label>
			<span class={label}>Kind</span>
			<select bind:value={form.kind} class="{input} mt-1">
				{#each kinds as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
			</select>
		</label>
		<label>
			<span class={label}>Order</span>
			<input
				type="number"
				inputmode="numeric"
				step="1"
				bind:value={form.sort_order}
				class="{input} mt-1"
			/>
		</label>
		<label class="col-span-2 sm:col-span-2">
			<span class={label}>Inside</span>
			<select bind:value={form.parent_id} class="{input} mt-1">
				<option value={null}>Nothing (top level)</option>
				{#each parents as p (p.location.id)}
					<option value={p.location.id}>{'\u00a0\u00a0'.repeat(p.depth)}{p.location.name}</option>
				{/each}
			</select>
		</label>
		<label class="col-span-2 sm:col-span-1">
			<span class={label}>Holds</span>
			<input
				type="number"
				inputmode="numeric"
				min="1"
				step="1"
				placeholder="Spools"
				bind:value={form.capacity}
				class="{input} mt-1"
			/>
		</label>
		{#if editingId === 'new'}
			<label>
				<span class={label}>How many</span>
				<input
					type="number"
					inputmode="numeric"
					min="1"
					max={MAX_BATCH}
					step="1"
					bind:value={count}
					class="{input} mt-1"
				/>
			</label>
			{#if many}
				<label>
					<span class={label}>Start at</span>
					<input
						type="number"
						inputmode="numeric"
						min="0"
						step="1"
						bind:value={start}
						class="{input} mt-1"
					/>
				</label>
				<p class="col-span-2 -mt-1 text-xs text-slate-500 sm:col-span-3 dark:text-slate-400">
					Adds {preview}, alike otherwise. Names you already have are skipped.
				</p>
			{/if}
		{/if}
		<label class="col-span-2 sm:col-span-3">
			<span class={label}>Description</span>
			<input type="text" bind:value={form.description} class="{input} mt-1" />
		</label>
		<div class="col-span-2 flex justify-end gap-2 sm:col-span-3">
			<button
				type="button"
				onclick={() => (editingId = null)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
			>
				Cancel
			</button>
			<button
				type="submit"
				disabled={busy}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
			>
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
	on a shelf, and say how many spools it holds to see the free spots. Lower order numbers come
	first.
</p>

{#if editingId === 'new'}{@render editor()}{/if}

{#if own.length === 0 && editingId !== 'new'}
	<p class="py-2 text-sm text-slate-500 dark:text-slate-400">No locations yet.</p>
{/if}
<ul class="divide-y divide-slate-100 dark:divide-slate-800">
	{#each tree as { location: l, depth } (l.id)}
		<li style:padding-left="{depth * 1.25}rem">
			{#if editingId === l.id}
				{@render editor()}
			{:else}
				<div class="flex items-center gap-3 py-2 text-sm">
					<div class="min-w-0 flex-1">
						<p class="font-medium">
							{#if depth}<span class="text-slate-500 dark:text-slate-400" aria-hidden="true">
									└
								</span>{/if}
							{l.name}
						</p>
						<p class="truncate text-xs text-slate-500 dark:text-slate-400">
							{kindLabel(l.kind)}{held(l) ? ` · ${held(l)}` : ''}{l.description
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
							class={link}
							aria-expanded={sharingId === l.id}
							onclick={() => openSharing(l.id)}
						>
							{l.share_count ? `Shared (${l.share_count})` : 'Share'}
						</button>
						<NfcLocationWrite id={l.id} name={l.name} class={link} />
						<button type="button" class={link} onclick={() => startEdit(l)}>Edit</button>
						<button
							type="button"
							class="text-sm text-slate-500 dark:text-slate-400 hover:text-red-600"
							aria-label="Delete {l.name}"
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
									class="rounded-lg border-0 bg-white px-2 py-1 text-sm ring-1 ring-slate-300 dark:bg-slate-800 dark:ring-slate-700"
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
								<span class={label}>Username</span>
								<input
									type="text"
									bind:value={shareName}
									autocapitalize="none"
									spellcheck="false"
									class="{input} mt-1"
								/>
							</label>
							<select bind:value={shareAccess} aria-label="Access" class="{input} w-auto">
								<option value="view">Can view</option>
								<option value="edit">Can edit and add</option>
							</select>
							<button
								type="submit"
								disabled={busy || !shareName.trim()}
								class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
							>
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
	<ul class="divide-y divide-slate-100 dark:divide-slate-800">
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
