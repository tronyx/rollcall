<script lang="ts">
	// Stocktake: walk up to a location, mark each spool Rollcall expects
	// there as seen (by a tap or a scan), and at the end see what wasn't.
	// Nothing is moved, marked empty or archived without a tap. The
	// stocktake is kept for the tab, so leaving the page and coming back
	// (or a phone reloading it) carries on where it was.
	import PageTitle from '#lib/components/PageTitle.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import CameraScanButton from '#lib/components/CameraScanButton.svelte';
	import NfcScanButton from '#lib/components/NfcScanButton.svelte';
	import { resolve } from '$app/paths';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import type { CheckSpool, Spool } from '#lib/api/types.ts';
	import { lookups } from '#lib/state/lookups.svelte.ts';
	import { viewOnly } from '#lib/state/session.svelte.ts';
	import { scanTaker } from '#lib/state/scan.svelte.ts';
	import { classify } from '#lib/util/scan.ts';
	import { inTreeOrder, shelfNote, withInsides } from '#lib/util/locations.ts';
	import { dateTime, grams } from '#lib/util/format.ts';
	import {
		clearSession,
		loadSession,
		saveSession,
		seenSince,
		type StocktakeSession
	} from '#lib/util/stocktake.ts';
	import { SvelteMap, SvelteSet } from 'svelte/reactivity';
	import { onMount, tick } from 'svelte';

	const scanClass =
		'flex items-center justify-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800';

	// The places you may change spools in: yours, and ones shared with you to edit.
	const places = $derived(inTreeOrder(lookups.locations.items.filter((l) => l.access !== 'view')));
	const placeName = (id: string | null) =>
		lookups.locations.items.find((l) => l.id === id)?.name ?? 'No location';

	let locationId = $state(page.url.searchParams.get('location_id') ?? '');
	let step = $state<'pick' | 'count' | 'summary'>('pick');
	let startedAt = $state('');
	/** Set when the page picked up a stocktake from before. */
	let resumed = $state(false);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);

	/** The spools Rollcall expects at the location, then any moved in. */
	let expected = $state<Spool[]>([]);
	const seen = new SvelteSet<string>();
	/** Spools scanned here that Rollcall has somewhere else. */
	let elsewhere = $state<Spool[]>([]);
	/** What was done to a spool not seen, by its id: "Marked empty." */
	const done = new SvelteMap<string, string>();
	const busy = new SvelteSet<string>();
	/** Spools being looked up after a scan: a tag held still is read again and again. */
	const looking = new Set<string>();

	// The weight typed for a seen spool, and which one's form is open.
	let weighing = $state<string | null>(null);
	let weight = $state<number | null>(null);
	/** A weight that would use the spool up, waiting for a yes. */
	let asking = $state<{ id: string; message: string; body: CheckSpool } | null>(null);

	/** Where a spool not seen goes, by its id: a location, or `none`. */
	const moveTo = new SvelteMap<string, string>();

	/** An unfinished stocktake of another location than the address asks for. */
	let pending = $state<StocktakeSession | null>(null);

	onMount(() => {
		lookups.locations.load();
		const kept = loadSession();
		if (!kept) return;
		// It carries on by itself only for the location asked for, or when none is.
		const asked = page.url.searchParams.get('location_id');
		if (!asked || asked === kept.locationId) void resume(kept);
		else pending = kept;
	});
	// While counting, a scan marks a spool seen instead of opening it.
	$effect(() => {
		if (step !== 'count') return;
		scanTaker.take = (text) => void scanned(text);
		return () => {
			scanTaker.take = null;
		};
	});
	// Keep the stocktake for the tab as it goes.
	$effect(() => {
		if (step === 'pick' || !startedAt) return;
		saveSession({
			locationId,
			startedAt,
			step,
			seen: [...seen],
			elsewhere: elsewhere.map((s) => s.id)
		});
	});
	// A location from the address that isn't one you may count (shared to
	// view only, or gone) isn't offered.
	$effect(() => {
		if (
			step === 'pick' &&
			lookups.locations.loaded &&
			locationId &&
			!places.some((p) => p.location.id === locationId)
		)
			locationId = '';
	});

	const name = (s: Spool) => `${s.brand_name} ${s.product_name ?? s.material_code}`;
	const label = (s: Spool) => s.color_name;
	/** "3 spools · 2400 g left" for an entry of several spools, else the grams left. */
	const amount = (s: Spool) =>
		`${s.spool_count > 1 ? `${s.spool_count} spools · ` : ''}${grams(s.remaining_weight_g)} left`;
	const here = $derived(placeName(locationId));
	const seenSpools = $derived(expected.filter((s) => seen.has(s.id)));
	const missing = $derived(expected.filter((s) => !seen.has(s.id)));

	async function load(): Promise<Spool[]> {
		const spools = await api.spools({ location_id: locationId });
		replaceState(`${resolve('/spools/stocktake')}?location_id=${locationId}`, page.state);
		return spools;
	}

	async function start(e?: SubmitEvent) {
		e?.preventDefault();
		if (!locationId) return;
		loading = true;
		error = null;
		note = null;
		try {
			expected = await load();
			seen.clear();
			elsewhere = [];
			done.clear();
			resumed = false;
			startedAt = new Date().toISOString();
			step = 'count';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not load the spools there.';
		} finally {
			loading = false;
		}
	}

	/** Picks up a stocktake from before: the spools checked since it started count as seen. */
	async function resume(kept: StocktakeSession) {
		pending = null;
		locationId = kept.locationId;
		loading = true;
		try {
			expected = await load();
			startedAt = kept.startedAt;
			seen.clear();
			for (const id of seenSince(expected, kept.startedAt, kept.seen)) seen.add(id);
			const found = await Promise.all(kept.elsewhere.map((id) => api.spool(id).catch(() => null)));
			// One moved here since is expected now.
			elsewhere = found.filter((s): s is Spool => !!s && !expected.some((x) => x.id === s.id));
			resumed = true;
			step = kept.step === 'summary' ? 'summary' : 'count';
		} catch {
			clearSession();
		} finally {
			loading = false;
		}
	}

	/** Drops the unfinished stocktake and starts the one the address asked for. */
	function discardAndStart() {
		clearSession();
		pending = null;
		void start();
	}

	/** Ends this stocktake and goes back to picking a location. */
	function startOver() {
		clearSession();
		startedAt = '';
		resumed = false;
		note = null;
		error = null;
		seen.clear();
		elsewhere = [];
		done.clear();
		step = 'pick';
	}

	/** Marks a spool seen, with a weight if one was typed. */
	async function check(s: Spool, body: CheckSpool = {}): Promise<boolean> {
		busy.add(s.id);
		error = null;
		try {
			const updated = await api.checkSpool(s.id, body);
			expected = expected.map((x) => (x.id === s.id ? updated : x));
			seen.add(s.id);
			return true;
		} catch (err) {
			// A weight that would use it up: asked, as every weigh-in form asks.
			if (err instanceof ApiError && err.code === 'would_empty' && body.allow_empty === false) {
				asking = {
					id: s.id,
					message: `${err.message} Save it anyway and mark the spool used up?`,
					body: { ...body, allow_empty: true }
				};
			} else error = err instanceof ApiError ? err.message : 'Could not mark it seen.';
			return false;
		} finally {
			busy.delete(s.id);
		}
	}

	async function saveWeight(e: SubmitEvent, s: Spool) {
		e.preventDefault();
		if (weight == null || Number.isNaN(weight)) return;
		asking = null;
		// With the empty spool's weight known, the scale's reading; else the grams left.
		const body: CheckSpool =
			s.tare_weight_g != null
				? { gross_reading_g: weight, allow_empty: false }
				: { remaining_g: weight, allow_empty: false };
		if (await check(s, body)) {
			weighing = null;
			weight = null;
		}
	}

	async function answerYes(s: Spool) {
		if (!asking) return;
		const body = asking.body;
		asking = null;
		if (await check(s, body)) {
			weighing = null;
			weight = null;
		}
	}

	/** A spool's id from a scan: a QR label or tag, else a label code or barcode. */
	async function spoolOf(text: string): Promise<string | null> {
		const s = classify(text, window.location.origin, BASE_PATH);
		if (s.kind === 'spool') return s.id;
		if (s.kind === 'location') return null;
		try {
			return (await api.barcode(s.code)).spool_id;
		} catch {
			return null;
		}
	}

	async function scanned(text: string) {
		// Each scan's result is new: what the last one said goes first, so a
		// screen reader reads out even the same words again.
		note = null;
		error = null;
		await tick();
		const id = await spoolOf(text);
		if (id) await found(id);
		else note = "That code isn't one of your spools.";
	}

	/** A spool scanned here: seen if expected, else offered to move here. */
	async function found(id: string) {
		// Being looked up already: a second reading of the same tag.
		if (looking.has(id)) return;
		// Seen or listed already: said so, so you know which spool was read.
		const before = seen.has(id)
			? expected.find((s) => s.id === id)
			: elsewhere.find((s) => s.id === id);
		if (before) {
			error = null;
			note = seen.has(id)
				? `${label(before)}: seen already.`
				: `${label(before)}: listed under Found here, kept elsewhere.`;
			return;
		}
		looking.add(id);
		note = null;
		error = null;
		try {
			const mine = expected.find((s) => s.id === id);
			if (mine) {
				if (await check(mine)) note = `${label(mine)} seen.`;
				return;
			}
			const s = await api.spool(id);
			elsewhere = [...elsewhere, s];
			note = `${label(s)}: ${whereItIs(s)}.`;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not find that spool.';
		} finally {
			looking.delete(id);
		}
	}

	/** Where Rollcall has a spool found here: the printer it's loaded in, or its location. */
	function whereItIs(s: Spool): string {
		const printer = s.in_printers[0];
		if (printer) return `Rollcall has it loaded in ${printer.printer_name}`;
		return `Rollcall has it at ${s.location_name ?? 'no location'}`;
	}

	/**
	 * "Move it here": the record follows the shelf, and the spool is seen. One
	 * Rollcall has loaded in a printer comes out of the printer, to here.
	 */
	async function moveHere(s: Spool) {
		busy.add(s.id);
		error = null;
		try {
			// Out of the printer: back to its own place when that is here (the
			// counted location or a box in it), else to the counted location.
			const counted = lookups.locations.items.find((l) => l.id === locationId);
			const home = s.location_id;
			const homeHere =
				!!home &&
				(home === locationId ||
					(!!counted && withInsides(counted, lookups.locations.items).has(home)));
			const moved = s.in_printers.length
				? await api.shelveSpool(s.id, homeHere ? null : locationId)
				: (await api.moveSpool(s.id, { location_id: locationId })).spool;
			elsewhere = elsewhere.filter((x) => x.id !== s.id);
			expected = [...expected, moved];
			busy.delete(s.id);
			await check(moved);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not move it.';
		} finally {
			busy.delete(s.id);
		}
	}

	/** Moves, marks empty or archives a spool not seen. */
	async function act(s: Spool, what: 'move' | 'empty' | 'archived') {
		busy.add(s.id);
		error = null;
		try {
			if (what === 'move') {
				const to = moveTo.get(s.id);
				if (!to) return;
				const place = to === 'none' ? null : to;
				await api.moveSpool(s.id, { location_id: place });
				done.set(s.id, `Moved to ${placeName(place)}.`);
			} else {
				const r = await api.batchSpools({ action: 'status', status: what, ids: [s.id] });
				if (r.failed.length) throw new Error(r.failed[0].error);
				done.set(s.id, what === 'empty' ? 'Marked empty.' : 'Archived.');
			}
		} catch (err) {
			error =
				err instanceof ApiError || err instanceof Error ? err.message : 'Could not change it.';
		} finally {
			busy.delete(s.id);
		}
	}
</script>

<svelte:head>
	<title>Stocktake · Rollcall</title>
</svelte:head>

{#snippet foundHere()}
	{#if elsewhere.length}
		<section aria-label="Found here, kept elsewhere">
			<h2 class="mb-1 font-semibold">Found here, kept elsewhere</h2>
			<ul class="divide-y divide-slate-100 dark:divide-line-soft">
				{#each elsewhere as s (s.id)}
					<li class="flex items-center gap-3 py-2">
						<ColorSwatch of={s} size="sm" />
						<div class="min-w-0 flex-1">
							<span class="font-medium">{label(s)}</span>
							<p class="truncate text-xs text-slate-500 dark:text-slate-400">
								{name(s)} · {amount(s)} · {whereItIs(s)}
							</p>
						</div>
						<button
							type="button"
							class="btn-primary py-1"
							disabled={busy.has(s.id) || s.access === 'view'}
							onclick={() => moveHere(s)}
						>
							{s.in_printers.length ? 'Back to shelf here' : 'Move it here'}
						</button>
					</li>
				{/each}
			</ul>
		</section>
	{/if}
{/snippet}

<div class="mb-4 flex items-end justify-between gap-2">
	<PageTitle eyebrow="Spools" title={step === 'pick' ? 'Stocktake' : `Stocktake: ${here}`} />
	{#if step === 'count'}
		<div class="flex items-center gap-2" data-write>
			<CameraScanButton
				class={scanClass}
				keepOpen
				message={error ?? note}
				messageIsError={!!error}
			/>
			<NfcScanButton
				class={scanClass}
				onSpool={(id) => void found(id)}
				onLocation={() => (note = "That's a location's tag. Scan the spools' tags.")}
			/>
		</div>
	{/if}
</div>

{#if viewOnly()}
	<Notice kind="info">A view-only account can't do a stocktake.</Notice>
{:else if step === 'pick'}
	{#if pending}
		{@const kept = pending}
		<Notice kind="warning" class="mb-4">
			<p class="mb-2">
				A stocktake of {placeName(kept.locationId)} from {dateTime(kept.startedAt)} isn't finished.
			</p>
			<div class="flex flex-wrap gap-2" data-write>
				<button type="button" class="btn-primary py-1" onclick={() => resume(kept)}>
					Carry on with {placeName(kept.locationId)}
				</button>
				<button
					type="button"
					class="rounded-lg px-3 py-1 text-sm font-semibold ring-1 ring-line-strong"
					disabled={!locationId}
					onclick={discardAndStart}
				>
					Start {here}
				</button>
			</div>
		</Notice>
	{/if}
	<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
		Pick a location. Rollcall lists the spools it expects there, and in the locations inside it.
		Scan or tap each one you see. At the end you see the ones you didn't.
	</p>
	<form class="flex flex-wrap items-end gap-3" onsubmit={start} data-write>
		<label class="block w-72">
			<span class="field-label">Location</span>
			<select class="field mt-1 w-full" bind:value={locationId} aria-label="Location">
				<option value="" disabled>Pick one</option>
				{#each places as { location: l, depth } (l.id)}
					<option value={l.id}>
						{'  '.repeat(depth)}{l.owner_username
							? `${l.name} (${l.owner_username})`
							: l.name + shelfNote(l)}
					</option>
				{/each}
			</select>
		</label>
		<button type="submit" class="btn-primary" disabled={!locationId || loading}>
			{loading ? 'Loading…' : 'Start'}
		</button>
	</form>
{:else}
	{#if resumed}
		<Notice kind="info" class="mb-4">
			Carrying on from earlier: this stocktake started {dateTime(startedAt)}. Select Start over
			below to begin again.
		</Notice>
	{/if}
	{#if step === 'count'}
		<div class="space-y-4" data-write-all>
			<p class="text-sm text-slate-600 dark:text-slate-300" role="status">
				{seen.size} of {expected.length} seen
			</p>
			{#if note}<p class="text-sm text-slate-700 dark:text-slate-200">{note}</p>{/if}
			{#if expected.length === 0}
				<p class="text-sm text-slate-500 dark:text-slate-400">
					Rollcall has no spools here. Scan any you find to move them here.
				</p>
			{/if}
			<ul class="divide-y divide-slate-100 dark:divide-line-soft">
				{#each expected as s (s.id)}
					<li class="py-2">
						<div class="flex items-center gap-3">
							<ColorSwatch of={s} size="sm" />
							<div class="min-w-0 flex-1">
								<span class="font-medium">{label(s)}</span>
								<p class="truncate text-xs text-slate-500 dark:text-slate-400">
									{name(s)} · {amount(s)}{s.label_code
										? ` · ${s.label_code}`
										: ''}{s.location_id !== locationId ? ` · ${s.location_name}` : ''}
								</p>
							</div>
							{#if seen.has(s.id)}
								<span class="text-sm font-medium text-emerald-700 dark:text-emerald-400">Seen</span>
								<button
									type="button"
									class="link-action"
									aria-expanded={weighing === s.id}
									onclick={() => {
										weighing = weighing === s.id ? null : s.id;
										weight = null;
										asking = null;
									}}
								>
									Add weight
								</button>
							{:else}
								<button
									type="button"
									class="btn-primary py-1"
									disabled={busy.has(s.id)}
									aria-label="Mark {label(s)} seen"
									onclick={() => check(s)}
								>
									Seen
								</button>
							{/if}
						</div>
						{#if weighing === s.id}
							<form class="mt-2 flex items-end gap-2 pl-9" onsubmit={(e) => saveWeight(e, s)}>
								<label class="block w-48">
									<span class="field-label">
										{s.tare_weight_g != null
											? 'Scale reading (g)'
											: s.spool_count > 1
												? `Grams left on all ${s.spool_count} spools`
												: 'Grams left'}
									</span>
									<input
										type="number"
										inputmode="decimal"
										min="0"
										step="0.1"
										required
										class="field mt-1 w-full"
										bind:value={weight}
									/>
								</label>
								<button type="submit" class="btn-primary" disabled={busy.has(s.id)}>Save</button>
							</form>
							{#if asking?.id === s.id}
								<div class="mt-2 pl-9">
									<Notice kind="warning">
										<p class="mb-2">{asking.message}</p>
										<ConfirmInline
											confirm="Use the spool up"
											cancel="Cancel"
											busy={busy.has(s.id)}
											onconfirm={() => answerYes(s)}
											oncancel={() => (asking = null)}
										/>
									</Notice>
								</div>
							{/if}
						{/if}
					</li>
				{/each}
			</ul>
			{@render foundHere()}
			<div class="flex flex-wrap gap-2">
				<button type="button" class="btn-primary" onclick={() => (step = 'summary')}>Finish</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
					onclick={startOver}
				>
					Start over
				</button>
			</div>
		</div>
	{:else}
		<div class="space-y-6" data-write-all>
			<section aria-label="Seen">
				<h2 class="mb-1 font-semibold">Seen ({seenSpools.length})</h2>
				{#if seenSpools.length === 0}
					<p class="text-sm text-slate-500 dark:text-slate-400">None.</p>
				{/if}
				<ul class="divide-y divide-slate-100 dark:divide-line-soft">
					{#each seenSpools as s (s.id)}
						<li class="flex items-center gap-3 py-2">
							<ColorSwatch of={s} size="sm" />
							<!-- A new tab, so the summary stays here. -->
							<a
								href={resolve('/spools/[id]', { id: s.id })}
								target="_blank"
								rel="noopener"
								class="min-w-0 flex-1"
							>
								<span class="font-medium">{label(s)}</span>
								<span class="block truncate text-xs text-slate-500 dark:text-slate-400">
									{name(s)} · {amount(s)}
								</span>
							</a>
						</li>
					{/each}
				</ul>
			</section>
			<section aria-label="Not seen">
				<h2 class="mb-1 font-semibold">Not seen ({missing.length})</h2>
				{#if missing.length === 0}
					<p class="text-sm text-slate-500 dark:text-slate-400">
						Every spool Rollcall expects here was seen.
					</p>
				{:else}
					<p class="mb-2 text-sm text-slate-600 dark:text-slate-300">
						Rollcall expects these here. Move them to where they are, mark them empty, or archive
						them. Nothing changes until you tap.
					</p>
				{/if}
				<ul class="divide-y divide-slate-100 dark:divide-line-soft">
					{#each missing as s (s.id)}
						<li class="py-2">
							<div class="flex items-center gap-3">
								<ColorSwatch of={s} size="sm" />
								<a
									href={resolve('/spools/[id]', { id: s.id })}
									target="_blank"
									rel="noopener"
									class="min-w-0 flex-1"
								>
									<span class="font-medium">{label(s)}</span>
									<span class="block truncate text-xs text-slate-500 dark:text-slate-400">
										{name(s)} · {amount(s)}{s.location_name ? ` · ${s.location_name}` : ''}
									</span>
								</a>
							</div>
							{#if done.has(s.id)}
								<p class="mt-1 pl-9 text-sm text-emerald-700 dark:text-emerald-400">
									{done.get(s.id)}
								</p>
							{:else}
								<div class="mt-2 flex flex-wrap items-center gap-2 pl-9">
									<select
										class="field py-1 text-sm"
										aria-label="Move {label(s)} to"
										value={moveTo.get(s.id) ?? ''}
										onchange={(e) => moveTo.set(s.id, e.currentTarget.value)}
									>
										<option value="" disabled>Move to…</option>
										<option value="none">No location</option>
										{#each places as { location: l, depth } (l.id)}
											<option value={l.id}>{'  '.repeat(depth)}{l.name}{shelfNote(l)}</option>
										{/each}
									</select>
									<button
										type="button"
										class="link-action disabled:opacity-50"
										disabled={busy.has(s.id) || !moveTo.get(s.id)}
										aria-label="Move {label(s)}"
										onclick={() => act(s, 'move')}
									>
										Move
									</button>
									<button
										type="button"
										class="link-action"
										disabled={busy.has(s.id)}
										aria-label="Mark {label(s)} empty"
										onclick={() => act(s, 'empty')}
									>
										Mark empty
									</button>
									<button
										type="button"
										class="link-action"
										disabled={busy.has(s.id)}
										aria-label="Archive {label(s)}"
										onclick={() => act(s, 'archived')}
									>
										Archive
									</button>
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			</section>
			{@render foundHere()}
			<div class="flex flex-wrap gap-2">
				<a href={resolve('/')} class="btn-primary" onclick={clearSession}>Done</a>
				<button
					type="button"
					class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
					onclick={() => (step = 'count')}
				>
					Back to the count
				</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
					onclick={startOver}
				>
					Start over
				</button>
			</div>
		</div>
	{/if}
{/if}
{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
