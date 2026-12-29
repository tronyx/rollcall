<script lang="ts">
	// What's printed of a saved order: each item ticked off or counted, and
	// the prints counted toward it.
	import { resolve } from '$app/paths';
	import type { Order, OrderLine, Print, PrintSuggestion } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import PrintSuggestionNote from './PrintSuggestionNote.svelte';
	import { dayOf, grams, printedAt } from '#lib/util/format.ts';
	import { platesDone } from '#lib/util/orders.ts';

	let {
		order,
		prints,
		busy,
		write,
		onprinted,
		onlink,
		onunlink,
		suggestions = [],
		onsuggested = () => {}
	}: {
		order: Order;
		/** Your recent prints, to count toward an item. */
		prints: Print[];
		busy: boolean;
		write: boolean;
		/** How many of an item are printed now, by hand. */
		onprinted: (item: OrderLine, printed: number) => void;
		/** Counts a print toward an item; true when it went through. */
		onlink: (itemId: string, printId: string, pieces: number) => Promise<boolean>;
		onunlink: (itemId: string, printId: string) => void;
		/** Finished prints that look made for this order. */
		suggestions?: PrintSuggestion[];
		/** After one is counted, marked or undone. */
		onsuggested?: () => void;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';

	// Prints counted toward an item.
	let linkPrint = $state<Record<string, string>>({});
	let linkPieces = $state<Record<string, number>>({});
	async function link(itemId: string) {
		if (!linkPrint[itemId]) return;
		const pieces = Math.max(1, Math.round(Number(linkPieces[itemId]) || 1));
		if (await onlink(itemId, linkPrint[itemId], pieces)) {
			linkPrint[itemId] = '';
			linkPieces[itemId] = 1;
		}
	}
	// Prints a slice still waits on can't be counted yet; newest first.
	const linkable = $derived(prints.filter((p) => !p.awaiting_print));
</script>

<section class="card mt-4" aria-label="What's printed">
	<h2 class="mb-1 font-semibold">What's printed</h2>
	<p class="mb-3 {hint}">
		Tick an item off when it's printed, or say how many are done. You can also count a print toward
		an item, with how many of it the print made; what the print took and cost goes toward the order.
		For a model printed one plate at a time, give the item its plates: each print counted toward it
		is then a plate, and a piece is printed once all its plates are.
	</p>
	{#if suggestions.length}
		<div class="mb-4 space-y-2" aria-label="Prints to count">
			{#each suggestions as s (s.print_id)}
				<PrintSuggestionNote suggestion={s} {write} showPrint onchange={onsuggested} />
			{/each}
		</div>
	{/if}
	<ul class="space-y-4">
		{#each order.items as item (item.id)}
			{@const plateText = platesDone(item)}
			{@const unit = item.plates > 1 ? 'plate' : 'piece'}
			<li>
				<div class="flex flex-wrap items-center gap-2">
					{#if write}
						<input
							type="checkbox"
							class="size-5 accent-emerald-600"
							checked={item.printed >= item.quantity}
							disabled={busy}
							aria-label="{item.description} printed"
							onchange={(e) => onprinted(item, e.currentTarget.checked ? item.quantity : 0)}
						/>
					{/if}
					{#if item.color_hex}<ColorSwatch hex={item.color_hex} size="custom" class="size-4" />{/if}
					<span class="font-medium">{item.description}</span>
					<span
						class="flex items-center gap-1 text-sm tabular-nums {item.printed >= item.quantity
							? 'text-emerald-700 dark:text-emerald-400'
							: 'text-slate-600 dark:text-slate-300'}"
					>
						{#if write && item.quantity > 1}
							<input
								type="number"
								min={item.printed - item.printed_by_hand}
								max={item.quantity}
								step="1"
								value={Math.min(item.printed, item.quantity)}
								disabled={busy}
								aria-label="How many {item.description} are printed"
								class="field w-20 py-1"
								onchange={(e) => onprinted(item, Number(e.currentTarget.value))}
							/>
						{:else}
							{Math.min(item.printed, item.quantity)}
						{/if}
						of {item.quantity} printed
					</span>
					{#if plateText}<span class="text-sm tabular-nums {hint}">{plateText}</span>{/if}
					{#if item.filament_name}<span class={hint}>{item.filament_name}</span>{/if}
				</div>
				{#if item.prints.length}
					<ul class="mt-1 ml-1 space-y-1 text-sm">
						{#each item.prints as p (p.print_id)}
							<li class="flex flex-wrap items-center gap-2">
								<span class={p.failed ? 'line-through' : ''}>{p.name}</span>
								<!-- Its pieces of all the plate made, and its share of the
								     plate's grams. -->
								<span
									class={hint}
									title={p.share_grams !== p.grams
										? `This order's share of the print's ${grams(p.grams)}`
										: undefined}
								>
									{p.pieces}{p.plate_pieces != null ? ` of ${p.plate_pieces}` : ''}
									{(p.plate_pieces ?? p.pieces) === 1 ? unit : `${unit}s`} · {grams(
										p.share_grams
									)}{p.finished_at ? ` · ${dayOf(p.finished_at)}` : ''}{p.failed ? ' · failed' : ''}
								</span>
								{#if p.plate_objects != null && item.plates <= 1}
									<!-- Found, not set: the order is charged the whole plate
									     until the print's pieces are. -->
									<a
										href={resolve('/prints')}
										class="text-xs font-medium text-accent-700 hover:underline dark:text-accent-400"
									>
										{p.plate_objects}
										{p.plate_objects === 1 ? 'object' : 'objects'} on the plate: set its pieces to share
										the plate
									</a>
								{/if}
								{#if write}
									<button
										type="button"
										class="text-xs font-medium text-slate-500 hover:underline dark:text-slate-400"
										disabled={busy}
										onclick={() => onunlink(item.id, p.print_id)}
									>
										Unlink
									</button>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
				{#if write}
					<div class="mt-2 flex flex-wrap items-center gap-2">
						<select
							bind:value={linkPrint[item.id]}
							class="field max-w-80 min-w-0 flex-1"
							aria-label="Print for {item.description}"
						>
							<option value="">Pick a print…</option>
							{#each linkable as p (p.id)}
								<option value={p.id}>{p.name} · {dayOf(printedAt(p))}</option>
							{/each}
						</select>
						<input
							type="number"
							min="1"
							step="1"
							placeholder="1"
							bind:value={linkPieces[item.id]}
							class="field w-20"
							aria-label={item.plates > 1 ? 'Plates it printed' : 'Pieces it made'}
						/>
						<button
							type="button"
							class="btn-outline font-semibold"
							disabled={busy || !linkPrint[item.id]}
							onclick={() => link(item.id)}
						>
							Count it
						</button>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
</section>
