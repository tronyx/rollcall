<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import NotFound from '#lib/components/NotFound.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError, latestOnly, SUPERSEDED } from '#lib/api/client.ts';
	import type {
		Filament,
		Location,
		Material,
		MovedSpools,
		Spool,
		WeightAdjustment,
		WeightEvent
	} from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import LogPrintDialog from '#lib/components/LogPrintDialog.svelte';
	import MoveDialog from '#lib/components/MoveDialog.svelte';
	import RefillDialog from '#lib/components/RefillDialog.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import {
		checkDeduct,
		checkReading,
		expectedGross,
		inUseWeight,
		maxDeduct,
		quickLabel
	} from '#lib/util/deduct.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ColorSuggestions from '#lib/components/ColorSuggestions.svelte';
	import DuplicateMerge from '#lib/components/DuplicateMerge.svelte';
	import { shareImage, spoolCard } from '#lib/util/shareCard.ts';
	import FavoriteButton from '#lib/components/FavoriteButton.svelte';
	import { canEdit as mayEdit, canWrite, ownsAndWrites } from '#lib/state/session.svelte.ts';
	import FilamentEditForm from '#lib/components/FilamentEditForm.svelte';
	import { finishLabel } from '#lib/util/finish.ts';
	import SpoolEditForm from '#lib/components/SpoolEditForm.svelte';
	import CustomFieldsSection from '#lib/components/CustomFieldsSection.svelte';
	import HumiditySection from '#lib/components/HumiditySection.svelte';
	import DryingSection from '#lib/components/DryingSection.svelte';
	import StockForecastLine from '#lib/components/StockForecastLine.svelte';
	import NfcWriteButton from '#lib/components/NfcWriteButton.svelte';
	import NfcMoveButton from '#lib/components/NfcMoveButton.svelte';
	import { openSpoolTag } from '#lib/util/openspool.ts';
	import { spoolUpdate } from '#lib/util/spoolUpdate.ts';
	import { webLink } from '#lib/util/links.ts';
	import { autofocus } from '#lib/actions/focus.ts';
	import { typing } from '#lib/util/shortcuts.ts';
	import { inTreeOrder, locationLabel, roomFor, roomNote } from '#lib/util/locations.ts';
	import PhotosSection from '#lib/components/PhotosSection.svelte';
	import TunedSettingsSection from '#lib/components/TunedSettingsSection.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount } from 'svelte';
	import {
		acquiredLine,
		dateTime,
		dayOf,
		metres,
		eventLabel,
		grams,
		levelColor,
		range,
		signedGrams,
		money,
		netWeight,
		spoolsLeft,
		valueLeft,
		changesSpoolCount
	} from '#lib/util/format.ts';

	const id = $derived(page.params.id ?? '');

	let spool = $state<Spool | null>(null);
	let filament = $state<Filament | null>(null);
	let events = $state<WeightEvent[]>([]);
	let detailsLoaded = $state(false);
	let locations = $state<Location[]>([]);
	let materials = $state<Material[]>([]);
	let sharedCount = $state<number | null>(null);
	// Spools of this filament still in stock, yours only, for the reorder alert.
	let inStock = $state<number | null>(null);
	let keep = $state<number | null>(null);
	let keepSaved = $state(false);
	let loadError = $state<string | null>(null);
	// No spool at this address: deleted, or a link that was never one.
	let notFound = $state(false);

	// Both are false for a view-only account, whatever was shared with it.
	const canEdit = $derived(mayEdit(spool));
	const isOwner = $derived(ownsAndWrites(spool));
	let editing = $state<'spool' | 'filament' | null>(null);
	let busy = $state(false);
	let actionError = $state<string | null>(null);
	let mode = $state<'print' | 'weigh' | 'set' | 'take' | null>(null);
	// A change that would use the spool up, waiting for a yes.
	let asking = $state<{ message: string; confirm: string; run: () => Promise<boolean> } | null>(
		null
	);
	// A move into a full location, waiting for what to do about it.
	let moveTarget = $state<Location | null>(null);
	let moveOpen = $state(false);
	let refillOpen = $state(false);
	let severalOpen = $state(false);
	// What "Buy again" added, to say so with a way there.
	let added = $state<Spool | null>(null);
	// Whether it joined a sealed entry that was already there.
	let addedTo = $state(false);
	let amount = $state<number | null>(null);
	/** The empty spool weight, asked for with the first weigh-in. */
	let tare = $state<number | null>(null);
	// Long histories fold, so the spool's details stay close on a phone.
	let allHistory = $state(false);
	const HISTORY_SHOWN = 8;
	let printName = $state('');
	let confirmDelete = $state(false);
	let duplicates = $state<Spool[]>([]);
	// Your other entries of this filament, such as the sealed spools one was
	// taken out of.
	let siblings = $state<Spool[]>([]);
	// All your spools, for colors that go with this one.
	let allSpools = $state<Spool[]>([]);
	let sharing = $state(false);
	let shareNote = $state<string | null>(null);

	async function share() {
		if (!spool) return;
		sharing = true;
		shareNote = null;
		try {
			const blob = await spoolCard(spool);
			const name = `${spool.brand_name} ${spool.color_name}`.replace(/[^\w -]+/g, '').trim();
			const how = await shareImage(blob, `${name || 'spool'}.png`, spool.color_name);
			if (how === 'saved') shareNote = 'Saved the image.';
		} catch (e) {
			shareNote = e instanceof Error ? e.message : 'Could not make the image.';
		} finally {
			sharing = false;
		}
	}
	const justSplit = $derived(page.url.searchParams.has('split'));

	const HISTORY_LIMIT = 500;
	const navButton =
		'rounded-lg px-3 py-1.5 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800';

	// Only the newest load counts: moving from one spool to the next while
	// the first is still loading must not show the first one's details under
	// the second, and a slow answer must not undo a newer one.
	const newestLoad = latestOnly();

	/** `quiet` keeps what's shown until the new data is in, for live updates. */
	async function load(spoolId: string, quiet = false) {
		loadError = null;
		notFound = false;
		if (!quiet) detailsLoaded = false;
		try {
			const r = await newestLoad(async (signal) => {
				const s = await api.spool(spoolId, { signal });
				if (signal.aborted) return null;
				spool = s;
				const [f, ev, locs, mats, all, dups] = await Promise.all([
					api.filament(s.filament_id, { signal }),
					api.weightEvents(spoolId, HISTORY_LIMIT, { signal }),
					api.locations(),
					api.materials(),
					api.spools({ include_empty: true }, { signal }),
					api.spoolDuplicates(spoolId).catch(() => [])
				]);
				return { s, f, ev, locs, mats, all, dups };
			});
			if (r === SUPERSEDED || r === null) return;
			const { s, f, ev, locs, mats, all, dups } = r;
			duplicates = dups;
			allSpools = all;
			filament = f;
			events = ev;
			locations = locs;
			materials = mats;
			sharedCount = all
				.filter((x) => x.filament_id === s.filament_id)
				.reduce((n, x) => n + x.spool_count, 0);
			siblings = all.filter(
				(x) =>
					x.filament_id === s.filament_id &&
					x.id !== s.id &&
					x.access === 'owner' &&
					x.status !== 'empty' &&
					x.status !== 'archived'
			);
			inStock = all
				.filter(
					(x) =>
						x.filament_id === s.filament_id &&
						x.access === 'owner' &&
						x.status !== 'empty' &&
						x.status !== 'archived'
				)
				.reduce((n, x) => n + x.spools_left, 0);
			keep = f.reorder_below;
			detailsLoaded = true;
		} catch (e) {
			// 404: it's gone. 400: the address isn't a spool's at all.
			if (e instanceof ApiError && (e.status === 404 || e.status === 400)) {
				notFound = true;
				spool = null;
			} else loadError = e instanceof ApiError ? e.message : 'Could not load this spool.';
		}
	}

	// Another spool's page: nothing of the last one's forms carries over.
	let shownId = '';
	function leftSpool() {
		mode = null;
		editing = null;
		asking = null;
		added = null;
		confirmDelete = false;
		actionError = null;
		moveOpen = false;
		refillOpen = false;
		severalOpen = false;
	}

	$effect(() => {
		if (!id) return;
		if (shownId && shownId !== id) leftSpool();
		shownId = id;
		load(id);
	});

	// Someone else changed something: reload, but not under an open form.
	let changedElsewhere = $state(false);
	onMount(() => onLiveChange(null, () => (changedElsewhere = true)));
	$effect(() => {
		if (!changedElsewhere || editing || mode || busy || confirmDelete || asking || !id) return;
		if (moveOpen || refillOpen || severalOpen) return;
		changedElsewhere = false;
		load(id, true);
	});

	const pct = $derived(spool ? Math.min(100, Math.max(0, spool.remaining_pct)) : 0);

	async function adjust(body: WeightAdjustment) {
		if (!spool) return false;
		busy = true;
		actionError = null;
		try {
			const res = await api.adjustWeight(spool.id, body);
			spool = res.spool;
			events = [res.event, ...events];
			asking = null;
			return true;
		} catch (e) {
			// It holds less than this page knew (it changed somewhere else):
			// ask, with what the server says.
			if (e instanceof ApiError && e.code === 'would_empty' && body.allow_empty === false) {
				asking = {
					message: `${e.message} Save it anyway and mark the spool used up?`,
					confirm: 'Use the spool up',
					run: () => adjust({ ...body, allow_empty: true })
				};
			} else actionError = e instanceof ApiError ? e.message : 'Something went wrong.';
			return false;
		} finally {
			busy = false;
		}
	}

	/**
	 * Takes filament off, but never more than is left without a word: that
	 * waits for a yes. More than the spool ever held is a typo.
	 */
	async function take(body: WeightAdjustment): Promise<boolean> {
		if (!spool) return false;
		const g = -(body.delta_g ?? 0);
		actionError = null;
		const check = checkDeduct(spool, g);
		if (check === 'impossible') {
			actionError = `That's more than this spool ever held (${grams(spool.initial_weight_g)}). Check the number.`;
			return false;
		}
		if (check === 'empties') {
			asking = {
				message: `Only ${grams(spool.remaining_weight_g)} is left, less than the ${grams(g)} to take. Take the rest and mark the spool used up?`,
				confirm: 'Take the rest',
				run: () => adjust({ ...body, allow_empty: true })
			};
			return false;
		}
		return adjust({ ...body, allow_empty: false });
	}

	async function answerYes() {
		if (!asking) return;
		if (await asking.run()) mode = null;
	}

	function openMode(m: typeof mode) {
		mode = mode === m ? null : m;
		amount = m === 'set' && spool ? spool.remaining_weight_g : null;
		tare = null;
		printName = '';
		actionError = null;
		asking = null;
	}

	/** Saves a scale reading, with the empty spool's weight first when it's new. */
	async function weighIn(reading: number, allowEmpty: boolean): Promise<boolean> {
		if (!spool) return false;
		if (spool.tare_weight_g == null) {
			if (tare === null || Number.isNaN(tare) || tare < 0) return false;
			if (!(await quickSave({ tare_weight_g: tare }))) return false;
		}
		return adjust({ kind: 'weigh_in', gross_reading_g: reading, allow_empty: allowEmpty });
	}

	async function submitAmount(e: SubmitEvent) {
		e.preventDefault();
		if (!spool || amount === null || Number.isNaN(amount)) return;
		let ok = false;
		if (mode === 'print') {
			if (amount <= 0) return;
			ok = await take({
				kind: 'print',
				delta_g: -amount,
				print_name: printName.trim() || undefined
			});
		} else if (mode === 'take') {
			if (amount <= 0) return;
			ok = await take({ kind: 'quick_adjust', delta_g: -amount });
		} else if (mode === 'weigh') {
			const t = spool.tare_weight_g ?? tare;
			if (t === null || Number.isNaN(t) || t < 0) return;
			const reading = amount;
			const check = checkReading(spool, reading, t);
			actionError = null;
			if (check.kind === 'too_much') {
				actionError = `${grams(reading)} is more than a full spool of this size weighs. Check the reading, or correct the net weight under "This spool" first.`;
				return;
			}
			if (check.kind !== 'ok') {
				asking = {
					message:
						check.kind === 'below_empty'
							? `${grams(reading)} is less than the empty spool weighs (${grams(t)}), so the reading or the empty spool weight is off. Saving it marks the spool used up.`
							: `${grams(reading)} is just the empty spool, so nothing is left. Saving it marks the spool used up.`,
					confirm: 'Save, it is used up',
					run: () => weighIn(reading, true)
				};
				return;
			}
			ok = await weighIn(reading, false);
		} else if (mode === 'set') {
			const delta = Math.round((amount - spool.remaining_weight_g) * 10) / 10;
			if (delta === 0) {
				mode = null;
				return;
			}
			ok = await adjust({ kind: 'correction', delta_g: delta, note: 'Set on the spool page' });
		}
		if (ok) mode = null;
	}

	/** Saves a few fields of the spool straight away, without the edit form. */
	async function saveKeep(e: SubmitEvent) {
		e.preventDefault();
		if (!filament) return;
		busy = true;
		actionError = null;
		keepSaved = false;
		try {
			const n = keep === null || Number.isNaN(keep) || keep <= 0 ? null : Math.floor(keep);
			filament = await api.setReorder(filament.id, n);
			keep = filament.reorder_below;
			keepSaved = true;
		} catch (err) {
			actionError = err instanceof ApiError ? err.message : 'Could not save the reorder alert.';
		} finally {
			busy = false;
		}
	}

	/** A location's tag was scanned: put the spool there. */
	async function moveTo(id: string): Promise<string | null> {
		const l = locations.find((x) => x.id === id);
		if (!l) return "That tag is for a location you can't put spools in.";
		if (spool?.location_id === id) return `It's already in ${l.name}.`;
		if (askAboutRoom(l)) return `${l.name} is full: choose what to do.`;
		return (await quickSave({ location_id: id }))
			? `Moved to ${locationLabel(l, locations)}.`
			: actionError;
	}

	/** Whether a move there needs a word first; opens the dialog for it if so. */
	function askAboutRoom(l: Location): boolean {
		if (!spool || roomFor(l, Math.max(1, spool.spools_left)) === 'room') return false;
		moveTarget = l;
		moveOpen = true;
		return true;
	}

	/** The location picker: straight there when there is room, a word first when not. */
	function pickLocation(select: HTMLSelectElement) {
		const to = select.value || null;
		const l = to ? locations.find((x) => x.id === to) : null;
		if (l && askAboutRoom(l)) {
			// Not moved yet: the picker goes back to where the spool is.
			select.value = spool?.location_id ?? '';
			return;
		}
		quickSave({ location_id: to });
	}

	function moved(result: MovedSpools) {
		spool = result.spool;
		// The locations' counts changed, and so may the entries beside this one.
		load(result.spool.id, true);
	}

	/** Drying started or ended. One spool of a sealed entry of several dries as its own entry. */
	async function dryingChanged(spoolId: string) {
		if (spool && spoolId !== spool.id) {
			await goto(resolve('/spools/[id]', { id: spoolId }) + '?split=1');
		} else if (spool) await load(spool.id, true);
	}

	async function quickSave(changes: Parameters<typeof spoolUpdate>[1]) {
		if (!spool) return false;
		busy = true;
		actionError = null;
		try {
			await landed(await api.updateSpool(spool.id, spoolUpdate(spool, changes)));
			return true;
		} catch (e) {
			actionError = e instanceof ApiError ? e.message : 'Could not save the change.';
			return false;
		} finally {
			busy = false;
		}
	}

	/**
	 * Shows a saved spool. Opening one spool of a sealed entry of several
	 * takes it out into its own entry, so the page moves to that one.
	 */
	async function landed(s: Spool) {
		if (spool && s.id !== spool.id) {
			editing = null;
			await goto(resolve('/spools/[id]', { id: s.id }) + '?split=1');
		} else {
			spool = s;
		}
	}

	/** "Take one out": one spool of this entry gets an entry of its own. */
	async function takeOneOut() {
		if (!spool) return;
		busy = true;
		actionError = null;
		try {
			await landed(await api.splitSpool(spool.id));
		} catch (e) {
			actionError = e instanceof ApiError ? e.message : 'Could not take the spool out.';
		} finally {
			busy = false;
		}
	}

	async function unlinkTag() {
		if (!spool) return;
		busy = true;
		actionError = null;
		try {
			spool = await api.unlinkPrinterTag(spool.id);
		} catch (e) {
			actionError = e instanceof ApiError ? e.message : 'Could not forget the tag.';
		} finally {
			busy = false;
		}
	}

	/** What a weigh-in or a new remaining weight would leave, before saving. */
	const preview = $derived.by(() => {
		if (!spool || amount === null || Number.isNaN(amount)) return null;
		if (mode === 'weigh') {
			const t = spool.tare_weight_g ?? tare;
			return t === null || Number.isNaN(t) ? null : Math.max(0, amount - t);
		}
		if (mode === 'print' || mode === 'take') return Math.max(0, spool.remaining_weight_g - amount);
		return null;
	});
	/** What the scale should say, from what Rollcall knows: a wrong reading stands out against it. */
	const expected = $derived(spool ? expectedGross(spool, spool.tare_weight_g ?? tare) : null);
	/** A reading at or under the empty spool, said while it's typed. */
	const readingWarning = $derived.by(() => {
		if (!spool || mode !== 'weigh' || amount === null || Number.isNaN(amount)) return null;
		const t = spool.tare_weight_g ?? tare;
		if (t === null || Number.isNaN(t)) return null;
		const check = checkReading(spool, amount, t);
		if (check.kind === 'below_empty') {
			return `That's less than the empty spool weighs (${grams(t)}). Check the reading.`;
		}
		if (check.kind === 'empties') return 'That is the empty spool alone: nothing would be left.';
		if (check.kind === 'too_much') return "That's more than a full spool of this size weighs.";
		return null;
	});

	function undo(ev: WeightEvent) {
		adjust({
			kind: 'correction',
			delta_g: -ev.delta_g,
			note: `Undo event ${ev.id}`,
			undoes: ev.id
		});
	}

	async function remove() {
		if (!spool) return;
		busy = true;
		try {
			await api.deleteSpool(spool.id);
			await goto(resolve('/'));
		} catch (e) {
			actionError = e instanceof ApiError ? e.message : 'Could not delete the spool.';
		} finally {
			busy = false;
		}
	}

	function filamentSaved(f: Filament) {
		filament = f;
		editing = null;
		// Names and swatch on the spool come from the filament.
		if (spool) load(spool.id);
	}

	const statusStyles: Record<Spool['status'], string> = {
		active: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200',
		sealed: 'bg-sky-100 text-sky-800 dark:bg-sky-900/60 dark:text-sky-200',
		drying: 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-200',
		empty: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300',
		archived: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300'
	};
	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const btn =
		'rounded-lg px-3 py-2 text-sm font-semibold ring-1 ring-slate-300 transition hover:bg-slate-50 disabled:opacity-40 active:scale-95 dark:ring-slate-700 dark:hover:bg-slate-800';
	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
</script>

<svelte:head>
	<title>
		{spool ? `${spool.color_name} · ${spool.brand_name}` : notFound ? 'Spool not found' : 'Spool'} · Rollcall
	</title>
</svelte:head>

<!-- Escape closes the weigh, print or set form. -->
<svelte:window
	onkeydown={(e) => {
		if (e.key === 'Escape' && mode && !moveOpen && !refillOpen && !severalOpen) {
			mode = null;
			asking = null;
			return;
		}
		if (typing(e) || !spool || !canEdit || editing) return;
		if (moveOpen || refillOpen || severalOpen) return;
		const m = ({ w: 'weigh', p: 'print', r: 'set' } as const)[e.key as 'w' | 'p' | 'r'];
		if (m) {
			e.preventDefault();
			openMode(m);
		}
	}}
/>

<div class="mb-4 flex items-center justify-end gap-3">
	{#if shareNote}<span class="text-sm text-slate-600 dark:text-slate-300" role="status">
			{shareNote}
		</span>{/if}
	{#if spool}
		<span class="flex flex-wrap justify-end gap-2">
			<NfcWriteButton
				url={window.location.origin + resolve('/spools/[id]', { id: spool.id })}
				tag={openSpoolTag({
					...spool,
					nozzle_temp_min_c: filament?.nozzle_temp_min_c ?? null,
					nozzle_temp_max_c: filament?.nozzle_temp_max_c ?? null
				})}
				class={navButton}
			/>
			<a
				href="{resolve('/labels')}?ids={spool.id}"
				class="{navButton} inline-flex items-center gap-1.5"
			>
				<MenuIcon name="tag" class="size-4" />Print label
			</a>
			<button type="button" class={navButton} onclick={share} disabled={sharing}>
				{sharing ? 'Making image…' : 'Share image'}
			</button>
		</span>
	{/if}
</div>

{#if notFound}
	<NotFound title="This spool isn't here">
		It may have been deleted, or the link may be old or mistyped.
	</NotFound>
{:else if loadError}
	<Notice kind="error">
		{loadError}
	</Notice>
{:else if !spool}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading spool…</p>
{:else}
	<!-- Two columns with room for them, ending at about the same height. On a
	     phone the columns come apart into one list, kept in reading order by
	     `order`: the spool and its history, its details, then the extras. -->
	<div class="grid gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
		<div class="max-lg:contents lg:space-y-4">
			<!-- Summary and weight -->
			<section class={card}>
				<header class="flex items-start gap-4">
					<ColorSwatch of={spool} label="{spool.color_name} swatch" />
					<div class="min-w-0 flex-1">
						<div class="flex flex-wrap items-center gap-2">
							<h1 class="text-xl font-bold tracking-tight">{spool.color_name}</h1>
							{#if canEdit}<FavoriteButton {spool} onChanged={(s) => (spool = s)} />{/if}
							<span
								class="rounded-full px-2 py-0.5 text-xs font-medium {statusStyles[spool.status]}"
							>
								{spool.status}
							</span>
							{#if spool.is_low_stock && spool.remaining_weight_g > 0}
								<span
									class="rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800 dark:bg-red-900/60 dark:text-red-200"
								>
									low
								</span>
							{/if}
							{#if spool.needs_drying}
								<span
									class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200"
								>
									needs drying
								</span>
							{/if}
							{#if spool.is_abrasive}
								<span
									class="rounded-full px-2 py-0.5 text-xs font-medium text-slate-700 ring-1 ring-slate-400 dark:text-slate-200 dark:ring-slate-500"
									title="Abrasive: needs a hardened nozzle"
								>
									abrasive
								</span>
							{/if}
						</div>
						<p class="text-sm text-slate-600 dark:text-slate-400">
							{spool.brand_name} · {spool.material_code}{spool.product_name
								? ` · ${spool.product_name}`
								: ''} · {spool.diameter_mm} mm
						</p>
						<p class="mt-0.5 flex flex-wrap gap-x-3 text-xs text-slate-500 dark:text-slate-400">
							{#if spool.location_name && !canEdit}<span class="inline-flex items-center gap-1">
									<MenuIcon name="pin" class="size-3.5" /><span class="sr-only">Location:</span>
									{spool.location_name}
								</span>{/if}
							{#if spool.owner_username}<span>
									{spool.owner_username}'s spool{canEdit
										? ', shared with you to edit'
										: ', shared with you to view'}
								</span>{/if}
							{#if spool.label_code}<span class="font-mono">#{spool.label_code}</span>{/if}
						</p>
					</div>
				</header>

				<div class="mt-4">
					<div class="flex items-baseline justify-between">
						<span
							class="text-3xl font-bold tabular-nums {spool.is_low_stock
								? 'text-red-600 dark:text-red-400'
								: ''}"
						>
							{grams(spool.remaining_weight_g)}
						</span>
						<span class="text-sm text-slate-500 tabular-nums dark:text-slate-400">
							{#if spoolsLeft(spool)}{spoolsLeft(spool)} ·{/if}
							of {netWeight(spool)} · {pct}%{spool.remaining_length_m != null
								? ` · ${metres(spool.remaining_length_m)} left`
								: ''}
						</span>
					</div>
					<div
						class="mt-2 h-3 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
						role="progressbar"
						aria-valuenow={pct}
						aria-valuemin={0}
						aria-valuemax={100}
						aria-label="Filament remaining"
						aria-valuetext="{pct}%{spool.is_low_stock ? ', low stock' : ''}"
					>
						<div
							class="h-full rounded-full transition-all {levelColor(pct, spool.is_low_stock)}"
							style:width="{pct}%"
						></div>
					</div>
				</div>

				<div class="mt-4 flex flex-wrap gap-2" class:hidden={!canEdit}>
					<button
						type="button"
						class="inline-flex items-center gap-1.5 rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm transition hover:bg-orange-800 disabled:opacity-40 active:scale-95"
						disabled={busy}
						aria-expanded={mode === 'weigh'}
						onclick={() => openMode('weigh')}
					>
						<MenuIcon name="scale" class="size-4" />Weigh
					</button>
					<button
						type="button"
						class={btn}
						disabled={busy}
						aria-expanded={mode === 'print'}
						onclick={() => openMode('print')}
					>
						Log print
					</button>
					{#each prefs.quick as g, i (i)}
						<button
							type="button"
							class={btn}
							disabled={busy || spool.remaining_weight_g <= 0}
							aria-label="Take {g} g"
							onclick={() => take({ kind: 'quick_adjust', delta_g: -g })}
						>
							{quickLabel(g)}
						</button>
					{/each}
					<button
						type="button"
						class={btn}
						disabled={busy || spool.remaining_weight_g <= 0}
						aria-expanded={mode === 'take'}
						aria-label="Take another amount"
						title="Another amount"
						onclick={() => openMode('take')}
					>
						−…
					</button>
					<button
						type="button"
						class={btn}
						disabled={busy}
						aria-expanded={mode === 'set'}
						onclick={() => openMode('set')}
					>
						Set remaining
					</button>
					{#if isOwner}
						<button
							type="button"
							class={spool.remaining_weight_g <= 0
								? 'rounded-lg bg-slate-900 px-3 py-2 text-sm font-semibold text-white transition active:scale-95 dark:bg-slate-100 dark:text-slate-900'
								: btn}
							onclick={() => (refillOpen = true)}
						>
							{spool.is_refill ? 'Refill' : 'Buy again'}
						</button>
					{/if}
				</div>
				{#if !canWrite()}
					<!-- A view-only account: nothing to ask the owner for. -->
					<Notice kind="info" class="mt-4">
						View only. Your account can look at this spool, and can't change it.
					</Notice>
				{:else if !canEdit}
					<!-- No buttons here: say why, instead of leaving a gap. -->
					<Notice kind="info" class="mt-4">
						View only. {spool.owner_username ?? 'Its owner'} shared this spool with you to look at, so
						there is nothing to change here. Ask them for edit access to log prints or move it.
					</Notice>
				{/if}
				{#if added}
					<Notice kind="success" class="mt-3" href={resolve('/spools/[id]', { id: added.id })}>
						{#if addedTo}
							Added to your sealed spools of this filament: {added.spool_count} there now. Open them →
						{:else}
							Added {added.spool_count > 1
								? `${added.spool_count} sealed spools`
								: 'a sealed spool'} of this filament. Open {added.spool_count > 1 ? 'them' : 'it'} →
						{/if}
					</Notice>
				{/if}

				{#if mode}
					<form onsubmit={submitAmount} class="mt-3 flex flex-wrap items-end gap-2">
						{#if mode === 'weigh' && spool.tare_weight_g == null}
							<label class="w-36">
								<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
									Empty spool (g)
								</span>
								<input
									type="number"
									inputmode="decimal"
									step="1"
									min="0"
									bind:value={tare}
									class="{input} mt-1"
									placeholder="e.g. 250"
									required
									use:autofocus
								/>
							</label>
						{/if}
						<label class="w-40">
							<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
								{mode === 'print'
									? 'Grams used'
									: mode === 'take'
										? 'Grams to take'
										: mode === 'weigh'
											? 'Scale reading (g)'
											: 'Grams left'}
							</span>
							{#key mode}
								<input
									type="number"
									inputmode="decimal"
									step={mode === 'print' ? '0.01' : '0.1'}
									min={mode === 'print' ? 0.01 : mode === 'take' ? 0.1 : 0}
									max={mode === 'weigh' ? undefined : maxDeduct(spool)}
									bind:value={amount}
									oninput={() => (asking = null)}
									aria-describedby="amount-help"
									class="{input} mt-1"
									required
									use:autofocus={!(mode === 'weigh' && spool.tare_weight_g == null)}
								/>
							{/key}
						</label>
						{#if mode === 'print'}
							<label class="min-w-40 flex-1">
								<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
									Print name (optional)
								</span>
								<input type="text" bind:value={printName} class="{input} mt-1" />
							</label>
						{/if}
						<div class="flex gap-2">
							<button
								type="submit"
								disabled={busy || !!asking}
								class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
							>
								Save
							</button>
							<button
								type="button"
								class={btn}
								onclick={() => {
									mode = null;
									asking = null;
								}}
							>
								Cancel
							</button>
						</div>
						{#if mode === 'weigh' && expected !== null}
							<!-- What Rollcall expects, so a wrong reading stands out before it's saved. -->
							<p
								class="w-full rounded-lg bg-slate-100 px-3 py-2 text-sm dark:bg-slate-800"
								data-testid="expected-reading"
							>
								Expect about <strong class="font-semibold tabular-nums">{grams(expected)}</strong>
								on the scale:
								{grams(inUseWeight(spool))} of filament plus the {grams(
									spool.tare_weight_g ?? tare ?? 0
								)} empty spool{spool.spools_left > 1 ? ', for the spool in use' : ''}.
							</p>
						{/if}
						{#if readingWarning}
							<p
								class="w-full text-sm font-medium text-amber-800 dark:text-amber-300"
								role="status"
							>
								{readingWarning}
							</p>
						{/if}
						<p
							id="amount-help"
							class="w-full text-xs text-slate-600 dark:text-slate-300"
							aria-live="polite"
						>
							{#if mode === 'weigh'}
								{spool.tare_weight_g == null
									? 'Weigh the whole spool. Enter the empty spool weight once (often on the box, or 150 to 250 g for plastic spools); Rollcall keeps it for next time.'
									: `Weigh the whole spool. Rollcall subtracts the empty spool's ${grams(spool.tare_weight_g)}.`}
							{:else if mode === 'set'}
								Grams of filament left, without the spool. It's logged as a correction.
							{/if}
							{#if preview !== null}
								<strong class="ml-1 font-semibold">→ {grams(preview)} left</strong>
							{/if}
						</p>
						{#if mode === 'print'}
							<button
								type="button"
								class="text-xs font-medium text-orange-700 hover:underline dark:text-orange-400"
								onclick={() => {
									mode = null;
									severalOpen = true;
								}}
							>
								More than one filament? Log them together
							</button>
						{/if}
					</form>
				{/if}
				{#if asking}
					<div class="mt-3" data-testid="confirm-empty">
						<Notice kind="warning">
							<p class="mb-2">{asking.message}</p>
							<ConfirmInline
								confirm={asking.confirm}
								cancel="Cancel"
								{busy}
								onconfirm={answerYes}
								oncancel={() => (asking = null)}
							/>
						</Notice>
					</div>
				{/if}
				{#if actionError}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">
						{actionError}
					</p>{/if}
				{#if canEdit}
					<div
						class="mt-4 grid grid-cols-1 gap-2 border-t border-slate-100 pt-3 sm:grid-cols-2 dark:border-slate-800"
					>
						<label>
							<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
								Status
							</span>
							<select
								class="{input} mt-1"
								value={spool.status}
								disabled={busy}
								onchange={(e) =>
									quickSave({
										status: (e.currentTarget as HTMLSelectElement).value as Spool['status']
									})}
							>
								{#each ['sealed', 'active', 'drying', 'empty', 'archived'] as st (st)}
									<option value={st}>{st[0].toUpperCase() + st.slice(1)}</option>
								{/each}
							</select>
						</label>
						<label>
							<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
								Location
							</span>
							<select
								class="{input} mt-1"
								value={spool.location_id ?? ''}
								disabled={busy}
								onchange={(e) => pickLocation(e.currentTarget)}
							>
								<option value="">None</option>
								{#each inTreeOrder(locations) as { location: l } (l.id)}
									<option value={l.id}>
										{locationLabel(l, locations)}{l.id === spool.location_id ? '' : roomNote(l)}
									</option>
								{/each}
							</select>
						</label>
						<NfcMoveButton
							class="col-span-full justify-self-start text-sm font-medium text-orange-700 hover:underline dark:text-orange-400"
							onLocation={moveTo}
						/>
					</div>
				{/if}
			</section>

			{#if duplicates.length > 0}
				<DuplicateMerge
					{spool}
					candidates={duplicates}
					onMerged={() => spool && load(spool.id, true)}
				/>
			{/if}

			<ColorSuggestions {spool} all={allSpools} class={card} />

			<!-- Weight history -->
			<section class={card}>
				<h2 class="mb-2 font-semibold">Weight history</h2>
				{#if !detailsLoaded && events.length === 0}
					<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
				{:else if events.length === 0}
					<p class="text-sm text-slate-500 dark:text-slate-400">No changes yet.</p>
				{:else}
					<ul class="divide-y divide-slate-100 text-sm dark:divide-slate-800">
						{#each allHistory ? events : events.slice(0, HISTORY_SHOWN) as ev, i (ev.id)}
							<li class="flex items-center gap-3 py-2">
								<div class="min-w-0 flex-1">
									<p class="font-medium">
										{eventLabel(ev.kind)}{ev.print_name ? ` · ${ev.print_name}` : ''}
									</p>
									<p class="text-xs text-slate-500 dark:text-slate-400">
										{dateTime(ev.created_at)}{ev.gross_reading_g != null
											? ` · scale ${grams(ev.gross_reading_g)}`
											: ''}{ev.note ? ` · ${ev.note}` : ''}
									</p>
								</div>
								<div class="text-right tabular-nums">
									<p
										class="font-semibold {ev.delta_g < 0
											? 'text-red-600 dark:text-red-400'
											: ev.delta_g > 0
												? 'text-emerald-700 dark:text-emerald-400'
												: ''}"
									>
										{signedGrams(ev.delta_g)}
									</p>
									<p class="text-xs text-slate-500 dark:text-slate-400">
										→ {grams(ev.weight_after_g)}
									</p>
								</div>
								{#if canEdit && i === 0 && ev.kind !== 'initial' && ev.delta_g !== 0 && !changesSpoolCount(ev)}
									<button
										type="button"
										class="-my-1 rounded px-2 py-1 text-sm font-semibold text-orange-700 dark:text-orange-400"
										disabled={busy}
										onclick={() => undo(ev)}
									>
										Undo
									</button>
								{/if}
							</li>
						{/each}
					</ul>
					{#if !allHistory && events.length > HISTORY_SHOWN}
						<button
							type="button"
							class="mt-2 text-sm font-semibold text-orange-700 hover:underline dark:text-orange-400"
							onclick={() => (allHistory = true)}
						>
							Show all {events.length} changes
						</button>
					{/if}
					{#if allHistory && events.length === HISTORY_LIMIT}
						<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
							Showing the latest {HISTORY_LIMIT} changes.
						</p>
					{/if}
				{/if}
			</section>

			<CustomFieldsSection bind:spool card="{card} max-lg:order-2" readonly={!canEdit} />

			<HumiditySection
				spoolId={spool.id}
				locationId={spool.location_id}
				card="{card} max-lg:order-2"
				readonly={!canEdit}
			/>

			<DryingSection
				{spool}
				card="{card} max-lg:order-2"
				readonly={!canEdit}
				onchanged={dryingChanged}
			/>

			<PhotosSection
				owner={{ spool_id: spool.id }}
				title="Photos of this spool"
				hint="The label, the box, how it printed."
				card="{card} max-lg:order-2"
				readonly={!canEdit}
			/>
			{#if filament}
				<PhotosSection
					owner={{ filament_id: filament.id }}
					title="Filament photos"
					hint={sharedCount !== null && sharedCount > 1
						? `Shared by all ${sharedCount} spools of this filament.`
						: 'Shared by every spool of this filament.'}
					card="{card} max-lg:order-2"
					readonly={!isOwner}
				/>
			{/if}
		</div>

		<div class="max-lg:contents lg:space-y-4">
			<!-- This spool -->
			<section class="{card} max-lg:order-1">
				<div class="mb-2 flex items-center justify-between">
					<h2 class="font-semibold">This spool</h2>
					{#if editing !== 'spool' && canEdit}
						<button
							type="button"
							class="-my-1 rounded px-2 py-1 text-sm font-semibold text-orange-700 dark:text-orange-400"
							aria-label="Edit this spool"
							onclick={() => (editing = 'spool')}
						>
							Edit
						</button>
					{/if}
				</div>
				{#if editing === 'spool'}
					<SpoolEditForm
						{spool}
						{locations}
						onSaved={async (s) => {
							editing = null;
							await landed(s);
						}}
						onCancel={() => (editing = null)}
					/>
				{:else}
					<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
						<dt class="text-slate-500 dark:text-slate-400">Net weight</dt>
						<dd>{netWeight(spool)}</dd>
						<dt class="text-slate-500 dark:text-slate-400">Comes as</dt>
						<dd>{spool.is_refill ? 'Refill' : 'Spool'}</dd>
						<dt class="text-slate-500 dark:text-slate-400">
							{spool.is_refill ? 'Reusable spool' : 'Empty spool'}
						</dt>
						<dd>{spool.tare_weight_g != null ? grams(spool.tare_weight_g) : '—'}</dd>
						<dt class="text-slate-500 dark:text-slate-400">Acquired</dt>
						<dd>{acquiredLine(spool) ?? '—'}</dd>
						<!-- What its owner paid isn't shared with someone who may only look. -->
						<dt class="text-slate-500 dark:text-slate-400" class:hidden={!canEdit}>Price</dt>
						<dd class:hidden={!canEdit}>
							{spool.purchase_price != null
								? `${spool.purchase_price.toFixed(2)} ${spool.currency}`
								: '—'}
							{#if valueLeft(spool) != null}
								<span class="text-slate-500 dark:text-slate-400">
									· {money(valueLeft(spool)!, spool.currency)} left
								</span>
							{/if}
							{#if spool.discounted}
								<span
									class="ml-1 rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-medium text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
								>
									<MenuIcon
										name="tag"
										class="mr-0.5 inline size-3 align-[-1px]"
									/>{spool.discount_note ?? 'Discounted'}
								</span>
							{/if}
						</dd>
						<dt class="text-slate-500 dark:text-slate-400">Lot</dt>
						<dd>{spool.lot_number ?? '—'}</dd>
						{#if spool.printer_tag}
							<dt class="text-slate-500 dark:text-slate-400">RFID tag</dt>
							<dd class="flex flex-wrap items-center gap-x-3">
								<span title={spool.printer_tag}>Linked: goes into its AMS slot by itself</span>
								{#if canEdit}
									<button
										type="button"
										class="text-sm font-semibold text-orange-700 disabled:opacity-50 dark:text-orange-400"
										disabled={busy}
										onclick={unlinkTag}
									>
										Forget tag
									</button>
								{/if}
							</dd>
						{/if}
						<dt class="text-slate-500 dark:text-slate-400">Opened</dt>
						<dd>{spool.opened_at ? dateTime(spool.opened_at) : '—'}</dd>
						<dt class="text-slate-500 dark:text-slate-400">Last dried</dt>
						<dd>{spool.last_dried_at ? dateTime(spool.last_dried_at) : '—'}</dd>
						{#if spool.dry_by}
							<dt class="text-slate-500 dark:text-slate-400">Dry by</dt>
							<dd class="flex flex-wrap items-center gap-x-3">
								<span
									class={spool.needs_drying ? 'font-medium text-amber-800 dark:text-amber-300' : ''}
								>
									{spool.needs_drying ? `Due since ${dayOf(spool.dry_by)}` : dayOf(spool.dry_by)}
								</span>
								{#if canEdit}
									<button
										type="button"
										class="text-sm font-semibold text-orange-700 dark:text-orange-400"
										onclick={() => quickSave({ last_dried_at: new Date().toISOString() })}
									>
										Dried it today
									</button>
								{/if}
							</dd>
						{/if}
						{#if spool.emptied_at}
							<dt class="text-slate-500 dark:text-slate-400">Emptied</dt>
							<dd>{dateTime(spool.emptied_at)}</dd>
						{/if}
						<dt class="text-slate-500 dark:text-slate-400">Added</dt>
						<dd>{dateTime(spool.created_at)}</dd>
					</dl>
					{#if spool.notes}
						<p class="mt-3 text-sm whitespace-pre-line text-slate-700 dark:text-slate-300">
							{spool.notes}
						</p>
					{/if}
					{#if canEdit && spool.spool_count > 1 && spool.spools_left > 1}
						<div class="mt-3 border-t border-slate-100 pt-3 dark:border-slate-800">
							<button type="button" class={btn} disabled={busy} onclick={takeOneOut}>
								Take one out
							</button>
							<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
								Gives one of these {spool.spool_count} spools an entry of its own{spool.status ===
									'active' || spool.status === 'drying'
									? ', the one in use'
									: ''}, to open, dry, move or weigh by itself. Opening one or putting it in a
								printer does this too.
							</p>
						</div>
					{/if}
				{/if}
			</section>

			{#if siblings.length > 0}
				<section class="{card} max-lg:order-1">
					<h2 class="mb-2 font-semibold">
						{justSplit ? 'Taken out of' : 'More of this filament'}
					</h2>
					<ul class="divide-y divide-slate-100 text-sm dark:divide-slate-800">
						{#each siblings as o (o.id)}
							<li>
								<a
									href={resolve('/spools/[id]', { id: o.id })}
									class="flex items-center justify-between gap-3 py-2 hover:text-orange-700 dark:hover:text-orange-400"
								>
									<span>
										{o.spool_count > 1 ? `${o.spool_count} spools` : '1 spool'},
										{o.status}{o.location_name ? ` · ${o.location_name}` : ''}
									</span>
									<span class="shrink-0 text-slate-500 tabular-nums dark:text-slate-400">
										{grams(o.remaining_weight_g)}
									</span>
								</a>
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			<!-- Filament -->
			{#if filament}
				<section class="{card} max-lg:order-1">
					<div class="mb-2 flex items-center justify-between">
						<h2 class="font-semibold">Filament</h2>
						{#if editing !== 'filament' && isOwner}
							<button
								type="button"
								class="-my-1 rounded px-2 py-1 text-sm font-semibold text-orange-700 dark:text-orange-400"
								aria-label="Edit the filament"
								onclick={() => (editing = 'filament')}
							>
								Edit
							</button>
						{/if}
					</div>
					{#if editing === 'filament'}
						<FilamentEditForm
							{filament}
							{materials}
							spoolCount={sharedCount}
							onSaved={filamentSaved}
							onCancel={() => (editing = null)}
						/>
					{:else}
						<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
							<dt class="text-slate-500 dark:text-slate-400">
								{filament.color_hexes.length > 1 ? 'Colors' : 'Color'}
							</dt>
							<dd class="flex flex-wrap items-center gap-x-3 gap-y-1">
								{#each filament.color_hexes as c, i (i)}
									<span class="inline-flex items-center gap-1">
										<ColorSwatch hex={c} size="xs" />
										<span class="font-mono text-xs">{c}</span>
									</span>
								{:else}
									—
								{/each}
								{#if filament.color_hexes.length > 1}
									<span class="text-slate-500 dark:text-slate-400">
										{filament.multi_color === 'gradient'
											? 'changing along the spool'
											: 'side by side'}
									</span>
								{/if}
							</dd>
							<dt class="text-slate-500 dark:text-slate-400">Finish</dt>
							<dd>{finishLabel(filament.finish) || '—'}</dd>
							<dt class="text-slate-500 dark:text-slate-400">Nozzle</dt>
							<dd>{range(filament.nozzle_temp_min_c, filament.nozzle_temp_max_c, '°C') ?? '—'}</dd>
							<dt class="text-slate-500 dark:text-slate-400">Bed</dt>
							<dd>{range(filament.bed_temp_min_c, filament.bed_temp_max_c, '°C') ?? '—'}</dd>
							<dt class="text-slate-500 dark:text-slate-400">Speed</dt>
							<dd>
								{range(filament.print_speed_min_mm_s, filament.print_speed_max_mm_s, ' mm/s') ??
									'—'}
							</dd>
							<dt class="text-slate-500 dark:text-slate-400">Drying</dt>
							<dd>
								{filament.drying_temp_c != null
									? `${filament.drying_temp_c}°C${filament.drying_time_min ? ` for ${filament.drying_time_min} min` : ''}`
									: '—'}
							</dd>
							<dt class="text-slate-500 dark:text-slate-400">TD value</dt>
							<dd>{filament.td_value ?? '—'}</dd>
							<dt class="text-slate-500 dark:text-slate-400">Abrasive</dt>
							<dd>
								{spool.is_abrasive ? 'Yes, use a hardened nozzle' : 'No'}{filament.is_abrasive ==
								null
									? ' (from the material)'
									: ''}
							</dd>
							{#if isOwner}
								<dt class="text-slate-500 dark:text-slate-400">Reorder</dt>
								<dd>
									<form onsubmit={saveKeep} class="flex flex-wrap items-center gap-2">
										<label class="flex items-center gap-1.5">
											<span>Keep at least</span>
											<input
												type="number"
												inputmode="numeric"
												min="1"
												step="1"
												placeholder="—"
												bind:value={keep}
												class="w-16 rounded-md border-0 bg-white px-2 py-1 text-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700"
											/>
											<span>spools</span>
										</label>
										<button
											type="submit"
											disabled={busy || keep === filament.reorder_below}
											class="text-sm font-semibold text-orange-700 disabled:opacity-40 dark:text-orange-400"
										>
											Save
										</button>
										{#if keepSaved}<span
												class="text-xs text-emerald-700 dark:text-emerald-400"
												role="status"
											>
												Saved.
											</span>{/if}
									</form>
									{#if inStock !== null && filament.reorder_below !== null}
										<p
											class="mt-1 text-xs {inStock < filament.reorder_below
												? 'font-medium text-amber-800 dark:text-amber-300'
												: 'text-slate-500 dark:text-slate-400'}"
										>
											{inStock} in stock{inStock < filament.reorder_below
												? ': time to reorder'
												: ''}
										</p>
									{/if}
									<StockForecastLine filamentId={filament.id} stamp={spool.remaining_weight_g} />
								</dd>
							{/if}
							{#if filament.source_url}
								{@const product = webLink(filament.source_url)}
								<dt class="text-slate-500 dark:text-slate-400">Product page</dt>
								<dd class="truncate">
									{#if product}
										<a
											href={product.href}
											target="_blank"
											rel="noopener noreferrer"
											class="tap-pad text-orange-700 hover:underline dark:text-orange-400"
										>
											{product.host}
										</a>
									{:else}
										<!-- Not a web address: shown as it is, never as a link. -->
										<span title={filament.source_url}>{filament.source_url}</span>
									{/if}
								</dd>
							{/if}
						</dl>
						{#if sharedCount !== null && sharedCount > 1}
							<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
								{sharedCount} spools share this filament's details.
							</p>
						{/if}
					{/if}
				</section>
			{/if}

			{#if filament}
				<TunedSettingsSection {filament} card="{card} max-lg:order-1" readonly={!isOwner} />
			{/if}

			<!-- Delete -->
			<section class="{card} max-lg:order-3" class:hidden={!isOwner}>
				{#if confirmDelete}
					<p class="text-sm">
						Delete this {spool.spool_count > 1 ? `entry (${spool.spool_count} spools)` : 'spool'} and
						its weight history? This can't be undone. To keep the history, archive it instead.
					</p>
					<div class="mt-3 flex flex-wrap gap-2">
						<button
							type="button"
							disabled={busy}
							onclick={remove}
							class="rounded-lg bg-red-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
							use:autofocus
						>
							Delete
						</button>
						<button
							type="button"
							class={btn}
							disabled={busy}
							onclick={async () => {
								if (await quickSave({ status: 'archived' })) confirmDelete = false;
							}}
						>
							Archive instead
						</button>
						<button type="button" class={btn} onclick={() => (confirmDelete = false)}>
							Cancel
						</button>
					</div>
				{:else}
					<button
						type="button"
						class="text-sm font-semibold text-red-600 dark:text-red-400"
						onclick={() => (confirmDelete = true)}
					>
						Delete {spool.spool_count > 1 ? 'entry' : 'spool'}…
					</button>
				{/if}
			</section>
		</div>
	</div>
{/if}

<MoveDialog bind:open={moveOpen} {spool} to={moveTarget} {locations} onMoved={moved} />
<RefillDialog
	bind:open={refillOpen}
	{spool}
	onCreated={(s) => {
		added = s;
		addedTo = false;
		if (spool) load(spool.id, true);
	}}
	onMerged={(s) => {
		added = s;
		addedTo = true;
		if (spool) load(spool.id, true);
	}}
/>
<LogPrintDialog
	bind:open={severalOpen}
	spoolId={spool?.id ?? null}
	onLogged={() => spool && load(spool.id, true)}
/>
