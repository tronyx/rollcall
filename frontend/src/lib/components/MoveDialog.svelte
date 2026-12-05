<script lang="ts">
	// Moving a spool somewhere that is full. A place for one spool (an AMS
	// slot, a dryer) that has one: swap the two, or move that one out to
	// somewhere else, in one step. A shelf that is over what it says fits:
	// a word first, and then it goes there if you say so.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Location, MovedSpools, MoveSpool, Spool } from '#lib/api/types.ts';
	import { inTreeOrder, locationLabel, placeable, roomNote } from '#lib/util/locations.ts';
	import { grams } from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import Modal from './Modal.svelte';

	let {
		open = $bindable(false),
		spool,
		to,
		locations,
		onMoved
	}: {
		open: boolean;
		spool: Spool | null;
		/** Where it is going. */
		to: Location | null;
		locations: Location[];
		onMoved: (moved: MovedSpools) => void;
	} = $props();

	// The spools in the way: there now, and not used up.
	let there = $state<Spool[] | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let outTo = $state('');

	$effect(() => {
		if (!open || !to || !spool) return;
		const [target, mover] = [to.id, spool.id];
		there = null;
		error = null;
		outTo = '';
		api
			.spools({ location_id: target })
			.then((all) => {
				there = all.filter(
					(s) =>
						s.location_id === target &&
						s.id !== mover &&
						s.status !== 'empty' &&
						s.status !== 'archived'
				);
			})
			.catch(() => (there = []));
	});

	const single = $derived(to?.capacity === 1 && (there?.length ?? 0) > 0);
	const from = $derived(locations.find((l) => l.id === spool?.location_id) ?? null);
	const fromName = $derived(from ? locationLabel(from, locations) : null);
	// Where the one in the way can go: its owner's places, but not this one.
	const elsewhere = $derived(
		there?.length
			? inTreeOrder(placeable(locations, there[0])).filter(({ location: l }) => l.id !== to?.id)
			: []
	);
	const names = $derived(
		!there?.length ? '' : there.length === 1 ? there[0].color_name : `${there.length} spools`
	);
	// Someone else's spool can't be left with no location by anyone but them.
	const canUnplace = $derived(!!there?.length && there.every((s) => s.access === 'owner'));

	async function move(body: MoveSpool) {
		if (!spool) return;
		busy = true;
		error = null;
		try {
			onMoved(await api.moveSpool(spool.id, body));
			open = false;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not move the spool.';
		} finally {
			busy = false;
		}
	}

	const primary =
		'rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50';
	const plain =
		'rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 hover:bg-slate-100 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
</script>

<Modal bind:open title={to ? `${to.name} is full` : 'Move'}>
	{#if spool && to}
		{#if there === null}
			<p class="py-6 text-center text-sm text-slate-500 dark:text-slate-400" role="status">
				Looking at what's there…
			</p>
		{:else}
			<p class="text-sm">
				{#if single}
					<strong class="font-semibold">{locationLabel(to, locations)}</strong> holds one spool, and {there.length ===
					1
						? 'this one is'
						: 'these are'} in it:
				{:else}
					<strong class="font-semibold">{locationLabel(to, locations)}</strong> holds
					{to.capacity}
					{to.capacity === 1 ? 'spool' : 'spools'} and has {to.spools_here}.
				{/if}
			</p>
			{#if single}
				<ul class="mt-2 space-y-1.5">
					{#each there as s (s.id)}
						<li
							class="flex items-center gap-3 rounded-lg bg-white px-3 py-2 text-sm ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700"
						>
							<ColorSwatch hex={s.color_hex} secondary={s.color_hex_secondary} size="sm" />
							<span class="min-w-0 flex-1">
								<span class="font-medium">{s.color_name}</span>
								<span class="text-slate-600 dark:text-slate-400">
									· {s.brand_name}
									{s.material_code}{s.label_code ? ` · #${s.label_code}` : ''}
								</span>
							</span>
							<span class="shrink-0 text-slate-600 tabular-nums dark:text-slate-400">
								{grams(s.remaining_weight_g)}
							</span>
						</li>
					{/each}
				</ul>
				<div class="mt-4 space-y-4">
					<div>
						<button
							type="button"
							class="{primary} w-full sm:w-auto"
							disabled={busy || (!from && !canUnplace)}
							onclick={() => move({ location_id: to.id, occupants: 'swap' })}
						>
							Swap them
						</button>
						<p class="mt-1 text-xs text-slate-600 dark:text-slate-300">
							{spool.color_name} goes in {to.name}; {names}
							{there.length === 1 ? 'goes' : 'go'}
							{fromName ? `to ${fromName}, where it came from` : 'out, to no location'}.
						</p>
					</div>
					<form
						class="flex flex-wrap items-end gap-2"
						onsubmit={(e) => {
							e.preventDefault();
							move({
								location_id: to.id,
								occupants: 'move',
								occupants_to: outTo === 'none' ? null : outTo
							});
						}}
					>
						<label class="min-w-48 flex-1">
							<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
								Or move {names} out to
							</span>
							<select bind:value={outTo} required class="{input} mt-1">
								<option value="" disabled>Pick a location…</option>
								{#each elsewhere as { location: l } (l.id)}
									<option value={l.id}>{locationLabel(l, locations)}{roomNote(l)}</option>
								{/each}
								{#if canUnplace}<option value="none">No location</option>{/if}
							</select>
						</label>
						<button type="submit" class={plain} disabled={busy || !outTo}>Move it out</button>
					</form>
				</div>
			{:else}
				<p class="mt-2 text-sm text-slate-600 dark:text-slate-300">
					You can still put {spool.color_name} there. If more fit than it says, change how many it holds
					in Settings, under Locations.
				</p>
				<div class="mt-4">
					<button
						type="button"
						class={primary}
						disabled={busy}
						onclick={() => move({ location_id: to.id })}
					>
						Put it there anyway
					</button>
				</div>
			{/if}
			{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">
					{error}
				</p>{/if}
			<div class="mt-4 flex justify-end border-t border-slate-200 pt-3 dark:border-slate-800">
				<button type="button" class={plain} onclick={() => (open = false)}>
					Cancel, leave it where it is
				</button>
			</div>
		{/if}
	{/if}
</Modal>
