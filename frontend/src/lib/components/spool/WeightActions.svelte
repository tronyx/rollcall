<script lang="ts">
	// Changing how much is left: weigh it, log a print, take a quick amount,
	// set the number, or buy the same again. The form for the chosen one opens
	// under the buttons, and a change that would use the spool up asks first.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import type { Spool, WeightAdjustment } from '#lib/api/types.ts';
	import { autofocus } from '#lib/actions/focus.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import LogPrintDialog from '#lib/components/LogPrintDialog.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import RefillDialog from '#lib/components/RefillDialog.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import {
		checkDeduct,
		checkReading,
		expectedGross,
		inUseWeight,
		maxDeduct,
		quickLabel
	} from '#lib/util/deduct.ts';
	import { grams } from '#lib/util/format.ts';
	import { typing } from '#lib/util/shortcuts.ts';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import LoadIntoPrinter from '#lib/components/LoadIntoPrinter.svelte';
	import { loadPrinters, printerList } from '#lib/state/printers.svelte.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	let mode = $state<'print' | 'weigh' | 'set' | 'take' | null>(null);
	// A change that would use the spool up, waiting for a yes.
	let asking = $state<{ message: string; confirm: string; run: () => Promise<boolean> } | null>(
		null
	);
	let amount = $state<number | null>(null);
	/** The empty spool weight, asked for with the first weigh-in. */
	let tare = $state<number | null>(null);
	let printName = $state('');
	let refillOpen = $state(false);
	let severalOpen = $state(false);
	// What "Add spool(s)" added, to say so with a way there.
	let added = $state<Spool | null>(null);
	// Whether it joined a sealed entry that was already there.
	let addedTo = $state(false);

	// The page doesn't reload under an open form or dialog.
	$effect(() => view.hold('weight', mode !== null || asking !== null));
	$effect(() => view.hold('weight-dialog', refillOpen || severalOpen));

	async function adjust(body: WeightAdjustment): Promise<boolean> {
		const ok = await view.adjust(body, (message) => {
			asking = {
				message: `${message} Save it anyway and mark the spool used up?`,
				confirm: 'Use the spool up',
				run: () => adjust({ ...body, allow_empty: true })
			};
		});
		if (ok) asking = null;
		return ok;
	}

	/**
	 * Takes filament off, but never more than is left without a word: that
	 * waits for a yes. More than the spool ever held is a typo.
	 */
	async function take(body: WeightAdjustment): Promise<boolean> {
		const g = -(body.delta_g ?? 0);
		view.actionError = null;
		const check = checkDeduct(spool, g);
		if (check === 'impossible') {
			view.actionError = `That's more than this spool ever held (${grams(spool.initial_weight_g)}). Check the number.`;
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

	// With printers, filament only comes off a spool loaded in one: until
	// it is, loading it takes the place of the buttons that take filament.
	onMount(() => {
		loadPrinters();
		// "Weigh" on a spool card opens the weigh form here.
		if (page.url.searchParams.get('weigh') === '1') openMode('weigh');
	});
	const notLoaded = $derived(
		printerList.printers.length > 0 && spool.in_printers.length === 0 && view.isOwner
	);
	let loadOpen = $state(false);
	async function placed(placedId: string) {
		loadOpen = false;
		// An entry of several gives one of its spools to the slot, as an
		// entry of its own: the page moves to that one.
		if (placedId !== spool.id) await goto(resolve('/spools/[id]', { id: placedId }) + '?split=1');
		else await view.reload();
	}

	unsaved(
		() =>
			mode !== null &&
			(changed(amount, mode === 'set' ? spool.remaining_weight_g : null) ||
				// changed() sees nothing to lose while there's no saved value.
				(mode !== 'set' && amount != null) ||
				tare != null ||
				!!printName.trim()),
		'the weight'
	);

	function openMode(m: typeof mode) {
		mode = mode === m ? null : m;
		amount = m === 'set' ? spool.remaining_weight_g : null;
		tare = null;
		printName = '';
		view.actionError = null;
		asking = null;
	}

	/** Saves a scale reading, with the empty spool's weight first when it's new. */
	async function weighIn(reading: number, allowEmpty: boolean): Promise<boolean> {
		if (spool.tare_weight_g == null) {
			if (tare === null || Number.isNaN(tare) || tare < 0) return false;
			if (!(await view.quickSave({ tare_weight_g: tare }))) return false;
		}
		return adjust({ kind: 'weigh_in', gross_reading_g: reading, allow_empty: allowEmpty });
	}

	async function submitAmount(e: SubmitEvent) {
		e.preventDefault();
		if (amount === null || Number.isNaN(amount)) return;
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
			view.actionError = null;
			if (check.kind === 'too_much') {
				view.actionError = `${grams(reading)} is more than a full spool of this size weighs. Check the reading, or correct the net weight under "This spool" first.`;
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
			// To the hundredth, as weights are kept: rounding to a tenth left
			// 0.03 g on a spool set to 0.
			const delta = Math.round((amount - spool.remaining_weight_g) * 100) / 100;
			if (delta === 0) {
				mode = null;
				return;
			}
			ok = await adjust({ kind: 'correction', delta_g: delta, note: 'Set on the spool page' });
		}
		if (ok) mode = null;
	}

	/** What a weigh-in or a new remaining weight would leave, before saving. */
	const preview = $derived.by(() => {
		if (amount === null || Number.isNaN(amount)) return null;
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
		if (mode !== 'weigh' || amount === null || Number.isNaN(amount)) return null;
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
</script>

<!-- Escape closes the weigh, print or set form; w, p and r open one. -->
<svelte:window
	onkeydown={(e) => {
		const dialog = view.holds('weight-dialog', 'move');
		if (e.key === 'Escape' && mode && !dialog) {
			mode = null;
			asking = null;
			return;
		}
		if (typing(e) || !view.canEdit || view.editing || dialog) return;
		const m = ({ w: 'weigh', p: 'print', r: 'set' } as const)[e.key as 'w' | 'p' | 'r'];
		if (m) {
			e.preventDefault();
			openMode(m);
		}
	}}
/>

<div class="mt-4 flex flex-wrap gap-2" class:hidden={!view.canEdit}>
	<button
		type="button"
		class="btn-primary inline-flex items-center gap-1.5 shadow-sm transition disabled:opacity-40 active:scale-95"
		disabled={view.busy}
		aria-expanded={mode === 'weigh'}
		onclick={() => openMode('weigh')}
	>
		<MenuIcon name="scale" class="size-4" />Weigh
	</button>
	{#if notLoaded}
		<button
			type="button"
			class="btn-press"
			disabled={view.busy}
			aria-expanded={loadOpen}
			onclick={() => (loadOpen = !loadOpen)}
		>
			Load into printer
		</button>
	{:else}
		<button
			type="button"
			class="btn-press"
			disabled={view.busy}
			aria-expanded={mode === 'print'}
			onclick={() => openMode('print')}
		>
			Log print
		</button>
		{#each prefs.quick as g, i (i)}
			<button
				type="button"
				class="btn-press"
				disabled={view.busy || spool.remaining_weight_g <= 0}
				aria-label="Take {g} g"
				onclick={() => take({ kind: 'quick_adjust', delta_g: -g })}
			>
				{quickLabel(g)}
			</button>
		{/each}
		<button
			type="button"
			class="btn-press"
			disabled={view.busy || spool.remaining_weight_g <= 0}
			aria-expanded={mode === 'take'}
			aria-label="Take another amount"
			title="Another amount"
			onclick={() => openMode('take')}
		>
			−…
		</button>
	{/if}
	<button
		type="button"
		class="btn-press"
		disabled={view.busy}
		aria-expanded={mode === 'set'}
		onclick={() => openMode('set')}
	>
		Set remaining
	</button>
	{#if view.isOwner}
		<button
			type="button"
			class={spool.remaining_weight_g <= 0
				? 'rounded-lg px-3 py-2 text-sm font-semibold transition active:scale-95 btn-strong'
				: 'btn-press'}
			onclick={() => (refillOpen = true)}
		>
			{spool.is_refill ? 'Add refill(s)' : 'Add spool(s)'}
		</button>
	{/if}
</div>
{#if notLoaded && view.canEdit}
	{#if loadOpen}
		<div class="mt-3 max-w-md">
			<LoadIntoPrinter {spool} onplaced={placed} oncancel={() => (loadOpen = false)} />
		</div>
	{:else}
		<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
			Not loaded in a printer. Filament comes off a spool once it's loaded; weighing it and setting
			what's left work anywhere.
		</p>
	{/if}
{/if}
{#if !canWrite()}
	<!-- A view-only account: nothing to ask the owner for. -->
	<Notice kind="info" class="mt-4">
		View only. Your account can look at this spool, and can't change it.
	</Notice>
{:else if !view.canEdit}
	<!-- No buttons here: say why, instead of leaving a gap. -->
	<Notice kind="info" class="mt-4">
		View only. {spool.owner_username ?? 'Its owner'} shared this spool with you to look at, so there is
		nothing to change here. Ask them for edit access to log prints or move it.
	</Notice>
{/if}
{#if added}
	<Notice kind="success" class="mt-3" href={resolve('/spools/[id]', { id: added.id })}>
		{#if addedTo}
			Added to your sealed spools of this filament: {added.spool_count} there now. Open them →
		{:else}
			Added {added.spool_count > 1 ? `${added.spool_count} sealed spools` : 'a sealed spool'} of this
			filament. Open {added.spool_count > 1 ? 'them' : 'it'} →
		{/if}
	</Notice>
{/if}

{#if mode}
	<form onsubmit={submitAmount} class="mt-3 flex flex-wrap items-end gap-2">
		{#if mode === 'weigh' && spool.tare_weight_g == null}
			<label class="w-36">
				<span class="field-label"> Empty spool (g) </span>
				<input
					type="number"
					inputmode="decimal"
					step="1"
					min="0"
					bind:value={tare}
					class="field w-full mt-1"
					placeholder="e.g. 250"
					required
					use:autofocus
				/>
			</label>
		{/if}
		<label class="w-40">
			<span class="field-label">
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
					class="field w-full mt-1"
					required
					use:autofocus={!(mode === 'weigh' && spool.tare_weight_g == null)}
				/>
			{/key}
		</label>
		{#if mode === 'print'}
			<label class="min-w-40 flex-1">
				<span class="field-label"> Print name (optional) </span>
				<input type="text" bind:value={printName} class="field w-full mt-1" />
			</label>
		{/if}
		<div class="flex gap-2">
			<button type="submit" disabled={view.busy || !!asking} class="btn-primary"> Save </button>
			<button
				type="button"
				class="btn-press"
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
				{grams(inUseWeight(spool))} of filament plus the {grams(spool.tare_weight_g ?? tare ?? 0)} empty
				spool{spool.spools_left > 1 ? ', for the spool in use' : ''}.
			</p>
		{/if}
		{#if readingWarning}
			<p class="w-full text-sm font-medium text-amber-800 dark:text-amber-300" role="status">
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
				class="text-xs font-medium text-accent-700 hover:underline dark:text-accent-400"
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
				busy={view.busy}
				onconfirm={answerYes}
				oncancel={() => (asking = null)}
			/>
		</Notice>
	</div>
{/if}
{#if view.actionError}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">
		{view.actionError}
	</p>{/if}

<RefillDialog
	bind:open={refillOpen}
	{spool}
	onCreated={(s) => {
		added = s;
		addedTo = false;
		view.reload();
	}}
	onMerged={(s) => {
		added = s;
		addedTo = true;
		view.reload();
	}}
/>
<LogPrintDialog bind:open={severalOpen} spoolId={spool.id} onLogged={() => view.reload()} />
