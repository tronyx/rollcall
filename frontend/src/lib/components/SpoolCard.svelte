<script lang="ts">
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool, WeightAdjustment, WeightEvent } from '#lib/api/types.ts';
	import {
		grams,
		levelColor,
		metres,
		money,
		netWeight,
		spoolsLeft,
		valueLeft
	} from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import FavoriteButton from './FavoriteButton.svelte';
	import { autofocus } from '#lib/actions/focus.ts';
	import { onDestroy } from 'svelte';
	import MenuIcon from './MenuIcon.svelte';

	let {
		spool,
		onChanged,
		selecting = false,
		selected = false,
		onSelect
	}: {
		spool: Spool;
		onChanged: (s: Spool) => void;
		/** Picking spools for a batch change: a tap selects instead of opening. */
		selecting?: boolean;
		selected?: boolean;
		onSelect?: (id: string) => void;
	} = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);
	let lastEvent = $state<WeightEvent | null>(null);
	let openedBy = $state(false);
	let logOpen = $state(false);
	let printGrams = $state<number | null>(null);
	let printName = $state('');
	let undoTimer: ReturnType<typeof setTimeout> | undefined;
	// A card that leaves the list takes its Undo countdown with it.
	onDestroy(() => clearTimeout(undoTimer));

	const statusStyles: Record<Spool['status'], string> = {
		active: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200',
		sealed: 'bg-sky-100 text-sky-800 dark:bg-sky-900/60 dark:text-sky-200',
		drying: 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-200',
		empty: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300',
		archived: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300'
	};
	const canDeduct = $derived(spool.remaining_weight_g > 0 && !busy);
	const pct = $derived(Math.min(100, Math.max(0, spool.remaining_pct)));
	const worth = $derived(valueLeft(spool));

	async function adjust(body: WeightAdjustment) {
		busy = true;
		error = null;
		try {
			const wasSealed = spool.status === 'sealed';
			const res = await api.adjustWeight(spool.id, body);
			openedBy = wasSealed && res.spool.status !== 'sealed' && body.kind !== 'correction';
			onChanged(res.spool);
			lastEvent = body.kind === 'correction' ? null : res.event;
			clearTimeout(undoTimer);
			undoTimer = setTimeout(() => (lastEvent = null), 8000);
			return true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Something went wrong.';
			return false;
		} finally {
			busy = false;
		}
	}

	const deduct = (g: number) => adjust({ kind: 'quick_adjust', delta_g: -g });

	async function logPrint(e: SubmitEvent) {
		e.preventDefault();
		if (!printGrams || printGrams <= 0) return;
		const ok = await adjust({
			kind: 'print',
			delta_g: -printGrams,
			print_name: printName.trim() || undefined
		});
		if (ok) {
			logOpen = false;
			printGrams = null;
			printName = '';
		}
	}

	function undo() {
		if (!lastEvent || lastEvent.delta_g === 0) return;
		adjust({
			kind: 'correction',
			delta_g: -lastEvent.delta_g,
			note: `Undo event ${lastEvent.id}`,
			undoes: lastEvent.id
		});
	}

	const btn =
		'rounded-lg px-3 py-2 text-sm font-semibold ring-1 transition disabled:opacity-40 active:scale-95';
</script>

<article
	class="relative flex flex-col gap-3 rounded-2xl bg-white p-4 shadow-sm ring-1 dark:bg-slate-900 {selected
		? 'ring-2 ring-orange-500'
		: 'ring-slate-200 dark:ring-slate-800'}"
	class:opacity-60={!selecting && (spool.status === 'empty' || spool.status === 'archived')}
>
	{#if selecting}
		<button
			type="button"
			class="absolute inset-0 z-20 flex items-start justify-end rounded-2xl p-3 {selected
				? 'bg-orange-500/10'
				: 'hover:bg-slate-500/5'}"
			aria-pressed={selected}
			aria-label="Select {spool.color_name}, {spool.brand_name} {spool.material_code}"
			onclick={() => onSelect?.(spool.id)}
		>
			<span
				class="flex size-6 items-center justify-center rounded-md text-sm font-bold ring-2 {selected
					? 'bg-orange-600 text-white ring-orange-600'
					: 'bg-white ring-slate-400 dark:bg-slate-900'}"
				aria-hidden="true"
			>
				{selected ? '✓' : ''}
			</span>
		</button>
	{/if}
	<header class="relative flex items-start gap-3">
		<ColorSwatch
			hex={spool.color_hex}
			secondary={spool.color_hex_secondary}
			label="{spool.color_name} swatch"
		/>
		<div class="min-w-0 flex-1">
			<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
				<h2 class="truncate font-semibold">
					<a
						href={resolve('/spools/[id]', { id: spool.id })}
						class="hover:underline after:absolute after:inset-0"
					>
						{spool.color_name}
					</a>
				</h2>
				<span class="rounded-full px-2 py-0.5 text-xs font-medium {statusStyles[spool.status]}">
					{spool.status}
				</span>
				{#if spool.is_low_stock && spool.remaining_weight_g > 0}
					<span
						class="rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800 dark:bg-red-950 dark:text-red-200"
					>
						low
					</span>
				{/if}
				{#if spool.needs_drying}
					<span
						class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200"
						title="Open long enough that its material may have taken on moisture"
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
				{#if spool.is_refill}
					<span
						class="rounded-full px-2 py-0.5 text-xs font-medium text-slate-600 ring-1 ring-slate-300 dark:text-slate-300 dark:ring-slate-600"
					>
						refill
					</span>
				{/if}
			</div>
			<p class="truncate text-sm text-slate-600 dark:text-slate-400">
				{spool.brand_name} · {spool.material_code}{spool.product_name
					? ` · ${spool.product_name}`
					: ''}
			</p>
			<p class="mt-0.5 flex flex-wrap gap-x-3 text-xs text-slate-500 dark:text-slate-400">
				{#if spool.location_name}<span class="inline-flex items-center gap-1">
						<MenuIcon name="pin" class="size-3.5 shrink-0" /><span class="sr-only">Location:</span>
						{spool.location_name}
					</span>{/if}
				{#if spool.owner_username}<span
						class="rounded-full bg-violet-100 px-2 text-violet-800 dark:bg-violet-950 dark:text-violet-200"
					>
						{spool.owner_username}'s{spool.access === 'view' ? ' · view only' : ''}
					</span>{/if}
				{#if spool.label_code}<span class="font-mono">#{spool.label_code}</span>{/if}
				{#if Number(spool.diameter_mm) !== 1.75}<span>{spool.diameter_mm} mm</span>{/if}
				{#if worth != null}<span title="What the filament left is worth">
						{money(worth, spool.currency)} left
					</span>{/if}
			</p>
			{#if spool.custom?.some((c) => c.value !== null)}
				<p class="mt-0.5 flex flex-wrap gap-x-3 text-xs text-slate-500 dark:text-slate-400">
					{#each spool.custom.filter((c) => c.value !== null) as c (c.field_id)}
						<span>
							{c.name}:
							{c.kind === 'boolean' ? (c.value === 'true' ? 'yes' : 'no') : c.value}
						</span>
					{/each}
				</p>
			{/if}
		</div>
		{#if !selecting}<FavoriteButton {spool} {onChanged} class="-mt-1 -mr-1" />{/if}
	</header>

	<div>
		<div class="flex items-baseline justify-between text-sm">
			<span
				class="text-lg font-semibold tabular-nums {spool.is_low_stock
					? 'text-red-600 dark:text-red-400'
					: ''}"
			>
				{grams(spool.remaining_weight_g)}
				{#if spool.remaining_length_m != null}<span
						class="text-xs font-normal text-slate-500 dark:text-slate-400"
					>
						· {metres(spool.remaining_length_m)}
					</span>{/if}
			</span>
			<span class="text-xs text-slate-500 tabular-nums dark:text-slate-400">
				{#if spoolsLeft(spool)}{spoolsLeft(spool)} ·{/if}
				of {netWeight(spool)} · {pct}%
			</span>
		</div>
		<div
			class="mt-1 h-2 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
			role="progressbar"
			aria-valuenow={pct}
			aria-valuemin={0}
			aria-valuemax={100}
			aria-label="Filament remaining"
			aria-valuetext="{grams(spool.remaining_weight_g)} left, {pct}%"
		>
			<div
				class="h-full rounded-full transition-all {levelColor(pct, spool.is_low_stock)}"
				style:width="{pct}%"
			></div>
		</div>
	</div>

	{#if logOpen}
		<form onsubmit={logPrint} class="flex flex-col gap-2">
			<div class="flex gap-2">
				<label class="flex w-28 shrink-0 flex-col gap-1 text-xs text-slate-600 dark:text-slate-400">
					Grams used
					<input
						type="number"
						inputmode="decimal"
						min="0.01"
						step="0.01"
						bind:value={printGrams}
						use:autofocus
						class="w-full rounded-lg border-0 px-3 py-2 text-sm text-slate-900 ring-1 ring-slate-300 dark:bg-slate-800 dark:text-slate-100 dark:ring-slate-700"
						required
					/>
				</label>
				<label
					class="flex min-w-0 flex-1 flex-col gap-1 text-xs text-slate-600 dark:text-slate-400"
				>
					Print name (optional)
					<input
						type="text"
						bind:value={printName}
						class="w-full rounded-lg border-0 px-3 py-2 text-sm text-slate-900 ring-1 ring-slate-300 dark:bg-slate-800 dark:text-slate-100 dark:ring-slate-700"
					/>
				</label>
			</div>
			<div class="flex gap-2">
				<button
					type="submit"
					disabled={busy}
					class="{btn} flex-1 bg-orange-700 text-white ring-orange-700"
				>
					Log print
				</button>
				<button
					type="button"
					class="{btn} flex-1 ring-slate-300 dark:ring-slate-700"
					onclick={() => (logOpen = false)}
				>
					Cancel
				</button>
			</div>
		</form>
	{:else if spool.access !== 'view'}
		<div class="flex gap-2">
			<button
				type="button"
				disabled={!canDeduct}
				onclick={() => deduct(10)}
				aria-label="Take 10 g from {spool.color_name}"
				class="{btn} flex-1 ring-slate-300 hover:bg-slate-50 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				−10g
			</button>
			<button
				type="button"
				disabled={!canDeduct}
				onclick={() => deduct(50)}
				aria-label="Take 50 g from {spool.color_name}"
				class="{btn} flex-1 ring-slate-300 hover:bg-slate-50 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				−50g
			</button>
			<button
				type="button"
				disabled={!canDeduct}
				onclick={() => (logOpen = true)}
				aria-label="Log a print from {spool.color_name}"
				class="{btn} flex-[1.4] bg-slate-900 text-white ring-slate-900 dark:bg-slate-100 dark:text-slate-900 dark:ring-slate-100"
			>
				Log print
			</button>
		</div>
	{/if}

	{#if lastEvent}
		<div
			class="flex items-center justify-between rounded-lg bg-slate-100 px-3 py-1.5 text-sm dark:bg-slate-800"
			role="status"
		>
			<span>
				{grams(Math.abs(lastEvent.delta_g))} deducted{lastEvent.print_name &&
				lastEvent.print_name !== 'Untitled print'
					? ` for ${lastEvent.print_name}`
					: ''}{openedBy ? ', marked opened' : ''}
			</span>
			<button
				type="button"
				class="-my-1 rounded px-2 py-1 font-semibold text-orange-700 dark:text-orange-400"
				onclick={undo}
				disabled={busy}
			>
				Undo
			</button>
		</div>
	{/if}
	{#if error}
		<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
	{/if}
</article>
