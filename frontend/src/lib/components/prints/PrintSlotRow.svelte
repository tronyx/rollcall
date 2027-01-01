<script lang="ts">
	// One filament of a print: what it was and how much, then either where it
	// was taken from (with Undo) or the spool to take it from. A filament
	// split because its spool ran out has a row for each spool's part.
	import { resolve } from '$app/paths';
	import { api } from '#lib/api/client.ts';
	import type { Print, PrintSlot } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import GramsEstimate from '#lib/components/GramsEstimate.svelte';
	import RanOutOffer from '#lib/components/prints/RanOutOffer.svelte';
	import SplitDialog from '#lib/components/prints/SplitDialog.svelte';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import { slotKey, type PrintsView } from '#lib/state/printsView.svelte.ts';
	import { grams, money } from '#lib/util/format.ts';
	import { splitChain, spoolLabel } from '#lib/util/prints.ts';

	let { view, print: p, slot: s }: { view: PrintsView; print: Print; slot: PrintSlot } = $props();

	const k = $derived(slotKey(p, s));
	// The parts before this one, and whether it is itself split.
	const chain = $derived(splitChain(p, s));
	const isSplit = $derived(p.slots.some((x) => x.split_from === s.slot));
	const whole = $derived(!isSplit && s.split_from == null);
	// A logged filament whose spool is gone has nothing to give back.
	const canSplit = $derived(
		!p.awaiting_print &&
			!isSplit &&
			(s.status === 'pending' || (s.status === 'logged' && !!s.spool_id)) &&
			(s.grams == null || s.grams > 0.01)
	);
	let splitting = $state(false);

	/** Undoes something; the message about having done it goes too. */
	function undo(ask: () => Promise<Print>) {
		view.notice = null;
		void view.act(k, ask);
	}

	function wasSplit(updated: Print) {
		const again = updated.slots.find((x) => x.split_from === s.slot)?.ran_out_again_at;
		view.notice =
			`Split ${p.name}'s filament between two spools.` +
			(again == null ? '' : ` It ran out again at ${again}%: split the second part there too.`);
		void view.act(k, async () => updated);
	}
</script>

{#snippet offer()}
	<RanOutOffer
		filament={s}
		spools={view.spools}
		grams={view.gramsOf(p, s)}
		busy={view.busy === k}
		onsplit={() => (splitting = true)}
		ondismiss={() => undo(() => api.notRanOut(p.id, s.slot))}
	/>
{/snippet}

{#snippet ranOutButton()}
	{#if canSplit}
		<button
			type="button"
			class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-accent-700 dark:text-slate-400 dark:hover:text-accent-400"
			disabled={view.busy === k}
			onclick={() => (splitting = true)}
		>
			Ran out partway
		</button>
	{/if}
{/snippet}

{#snippet undoSplitButton()}
	{#if s.split_from != null && !isSplit}
		<button
			type="button"
			class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
			disabled={view.busy === k}
			title="Put both spools back and make this one filament again."
			onclick={() => undo(() => api.unsplitPrintSlot(p.id, s.slot))}
		>
			Undo split
		</button>
	{/if}
{/snippet}

<li class="py-2">
	<div class="flex items-center gap-3">
		<ColorSwatch hex={s.color_hex} size="sm" label={s.filament_type ?? 'Filament'} />
		<div class="min-w-0 flex-1">
			<p class="truncate text-sm font-medium">
				{s.profile_name ?? `Filament ${chain[0]?.slot ?? s.slot}`}
			</p>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				{s.printer_slot_label ?? `Slot ${chain[0]?.slot ?? s.slot}`}{#if s.filament_type}&nbsp;· {s.filament_type}{/if}
				{#if s.split_from != null}· after a spool ran out{:else if isSplit}· until it ran out{/if}
			</p>
		</div>
		{#if s.grams != null}
			<span class="text-sm font-semibold tabular-nums">{grams(s.grams)}</span>
		{:else if s.status === 'pending'}
			<span
				class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-800 dark:bg-amber-950 dark:text-amber-200"
			>
				needs grams
			</span>
		{/if}
	</div>

	{#if s.status === 'logged'}
		{#if s.ran_out_again_at != null && canSplit}
			<div class="mt-2 pl-9">{@render offer()}</div>
		{/if}
		<div class="mt-1 flex flex-wrap items-center justify-between gap-2 pl-9 text-sm">
			{#if s.spool && s.spool_id}
				<a
					href={resolve('/spools/[id]', { id: s.spool_id })}
					class="tap-pad min-w-0 truncate text-emerald-700 hover:underline dark:text-emerald-400"
				>
					✓ Taken from {spoolLabel(s.spool)}{s.cost != null && s.currency
						? ` · ${money(s.cost, s.currency)}`
						: ''}
				</a>
			{:else if s.used}
				<!-- The spool is gone; what it was and cost is kept with the print. -->
				<span class="min-w-0 break-words text-emerald-700 dark:text-emerald-400">
					✓ Taken from {s.used.brand_name}
					{s.used.material_code} · {s.used.color_name}{s.cost != null && s.currency
						? ` · ${money(s.cost, s.currency)}`
						: ''}
					<span class="text-slate-500 dark:text-slate-400">(spool deleted)</span>
				</span>
			{:else}
				<span class="text-emerald-700 dark:text-emerald-400">✓ Logged</span>
			{/if}
			<div class="ml-auto flex flex-wrap justify-end gap-x-1 gap-y-2">
				{@render ranOutButton()}
				{@render undoSplitButton()}
				<button
					type="button"
					class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
					disabled={view.busy === k}
					onclick={() => undo(() => api.undoPrintSlot(p.id, s.slot))}
				>
					Undo
				</button>
			</div>
		</div>
	{:else if s.status === 'skipped'}
		<div class="mt-1 flex items-center justify-between gap-2 pl-9 text-sm">
			<span class="mr-auto text-slate-500 dark:text-slate-400">Skipped</span>
			{@render undoSplitButton()}
			<button
				type="button"
				class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 dark:text-slate-400"
				disabled={view.busy === k}
				onclick={() => undo(() => api.undoPrintSlot(p.id, s.slot))}
			>
				Undo
			</button>
		</div>
	{:else if !p.awaiting_print}
		{@const choices = view.choicesFor(p, s)}
		{@const g = view.gramsOf(p, s)}
		<div class="mt-2 space-y-2 pl-9">
			{#if s.grams == null}
				<label class="block text-xs text-slate-600 dark:text-slate-300">
					{p.printer_id
						? 'The printer didn’t say how much this used, so enter it'
						: 'Enter what it used'}, from the slicer or the printer’s screen.
					<span class="mt-1 flex items-center gap-2">
						<input
							type="number"
							inputmode="decimal"
							min="0.01"
							step="0.01"
							placeholder="Grams"
							aria-label="Grams used from slot {s.slot}"
							value={k in view.typed ? (view.typed[k] ?? '') : (s.estimated_grams ?? '')}
							oninput={(e) => {
								const v = e.currentTarget.valueAsNumber;
								view.typed[k] = Number.isNaN(v) ? null : v;
							}}
							class="field w-28 py-1.5"
						/>
						g
					</span>
					<GramsEstimate slot={s} />
				</label>
			{/if}
			{#if s.ran_out_at != null}
				{@render offer()}
			{:else if choices.length}
				{@const low = view.short(p, s)}
				{#if low}
					<p class="text-xs text-amber-700 dark:text-amber-400" role="status">
						That's more than this spool has left ({grams(low.remaining_weight_g)}). Taking it marks
						the spool as used up.
					</p>
				{/if}
				<div class="flex flex-wrap gap-2">
					<SpoolPicker
						class="w-full basis-full"
						label="Spool for slot {s.slot}"
						spools={choices}
						value={view.picked[k] ?? choices[0].id}
						onpick={(id) => {
							if (id) view.picked[k] = id;
						}}
					/>
					<button
						type="button"
						class="btn-primary px-3"
						disabled={view.busy === k || g == null}
						onclick={() => view.log(p, s)}
					>
						{g == null ? 'Take' : `Take ${grams(g)}`}
					</button>
					<button
						type="button"
						class="rounded-lg px-3 py-2 text-sm font-semibold ring-1 ring-line-strong"
						disabled={view.busy === k}
						onclick={() => view.act(k, () => api.assignPrintSlot(p.id, s.slot, { skip: true }))}
					>
						Skip
					</button>
					{#if whole && p.slots.length > 1}
						<button
							type="button"
							class="rounded-lg px-3 py-2 text-sm font-semibold text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
							disabled={view.busy === k}
							onclick={() => view.act(k, () => api.removePrintSlot(p.id, s.slot))}
						>
							Remove
						</button>
					{/if}
				</div>
				{#if s.profile_name}
					<label class="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
						<input
							type="checkbox"
							class="size-4 accent-accent-600"
							checked={view.remember[k] ?? true}
							onchange={(e) => (view.remember[k] = e.currentTarget.checked)}
						/>
						{#if s.color_hex}
							<span>
								Next time “{s.profile_name}” prints in this color{' '}
								<ColorSwatch hex={s.color_hex} size="xs" class="align-[-2px]" />, take it from this
								spool's filament by itself
							</span>
						{:else}
							Next time, use this spool's filament for “{s.profile_name}” by itself
						{/if}
					</label>
				{/if}
			{:else}
				<p class="text-sm text-slate-500 dark:text-slate-400">
					No open or sealed spools to take it from.
					<button
						type="button"
						class="link-action"
						onclick={() => view.act(k, () => api.assignPrintSlot(p.id, s.slot, { skip: true }))}
					>
						Skip
					</button>
					{#if whole && p.slots.length > 1}
						·
						<button
							type="button"
							class="link-action"
							onclick={() => view.act(k, () => api.removePrintSlot(p.id, s.slot))}
						>
							Remove
						</button>
					{/if}
				</p>
			{/if}
			{#if s.ran_out_at == null && (canSplit || !whole)}
				<div class="-ml-2 flex flex-wrap gap-x-1 gap-y-2 pt-1">
					{@render ranOutButton()}
					{@render undoSplitButton()}
				</div>
			{/if}
		</div>
	{/if}
</li>

{#if splitting}
	<SplitDialog
		bind:open={splitting}
		print={p}
		slot={s}
		spools={view.spools}
		grams={view.gramsOf(p, s)}
		spoolId={s.status === 'pending' ? view.spoolFor(p, s) : null}
		remember={view.remember[k] ?? true}
		onsplit={wasSplit}
	/>
{/if}
