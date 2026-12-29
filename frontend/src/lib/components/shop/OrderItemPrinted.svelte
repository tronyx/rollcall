<script module lang="ts">
	export type StockChange = { keep: string } | { take: number } | 'return';
</script>

<script lang="ts">
	// What's printed of one saved item: ticked off or counted, and the
	// prints counted toward it. It saves by itself, though it sits in the
	// order's form: its boxes have form="", which keeps them out of it.
	import { resolve } from '$app/paths';
	import type { OrderLine, Print } from '#lib/api/types.ts';
	import Help from '#lib/components/Help.svelte';
	import { dayOf, grams, printedAt } from '#lib/util/format.ts';
	import { platesDone } from '#lib/util/orders.ts';

	let {
		item,
		prints,
		busy,
		write,
		onprinted,
		onlink,
		onunlink,
		takes = false,
		onstock
	}: {
		item: OrderLine;
		/** Your recent prints, to count toward it. */
		prints: Print[];
		busy: boolean;
		write: boolean;
		/** How many of it are printed now. */
		onprinted: (item: OrderLine, printed: number) => void;
		/** Counts a print toward it; true when it went through. */
		onlink: (itemId: string, printId: string, pieces: number) => Promise<boolean>;
		onunlink: (itemId: string, printId: string) => void;
		/** Whether its order is at a stage that takes pieces from stock. */
		takes?: boolean;
		/** Keeps a print's leftovers, takes pieces from stock or puts them back. */
		onstock: (itemId: string, what: StockChange) => void;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';

	const all = $derived(item.printed >= item.quantity);
	const plateText = $derived(platesDone(item));
	const unit = $derived(item.plates > 1 ? 'plate' : 'piece');
	/** As many as it still needs, or all there are. */
	const usable = $derived(takes ? Math.min(item.in_stock, item.quantity - item.printed) : 0);
	// Prints a slice still waits on can't be counted yet; newest first.
	const linkable = $derived(prints.filter((p) => !p.awaiting_print));

	let counting = $state(false);
	let printId = $state('');
	let pieces = $state<number | null>(null);
	async function link() {
		if (!printId) return;
		if (await onlink(item.id, printId, Math.max(1, Math.round(Number(pieces) || 1)))) {
			printId = '';
			pieces = null;
			counting = false;
		}
	}
</script>

<div class="mt-3 border-t border-line pt-3 dark:border-line-soft">
	<div class="flex flex-wrap items-center gap-2 text-sm">
		{#if write}
			<input
				type="checkbox"
				form=""
				class="size-5 accent-emerald-600"
				checked={all}
				disabled={busy}
				aria-label="{item.description} printed"
				onchange={(e) => onprinted(item, e.currentTarget.checked ? item.quantity : 0)}
			/>
		{/if}
		<span
			class="flex items-center gap-1 font-medium tabular-nums {all
				? 'text-emerald-700 dark:text-emerald-400'
				: 'text-slate-600 dark:text-slate-300'}"
		>
			{#if write && item.quantity > 1}
				<input
					type="number"
					form=""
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
		{#if plateText}<span class="tabular-nums {hint}">{plateText}</span>{/if}
		{#if write && linkable.length}
			<span class="flex items-center gap-1 sm:ml-auto">
				<button
					type="button"
					class="link-action"
					aria-expanded={counting}
					onclick={() => (counting = !counting)}
				>
					Count a print
				</button>
				<Help id="order.countPrint" label="Count a print" />
			</span>
		{/if}
	</div>
	{#if write && (usable > 0 || item.from_stock > 0)}
		<p class="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
			{#if usable > 0}
				<span>
					{item.in_stock} in stock.
					<button
						type="button"
						class="link-action"
						disabled={busy}
						onclick={() => onstock(item.id, { take: usable })}
					>
						Use {usable}
					</button>
				</span>
			{/if}
			{#if item.from_stock > 0}
				<span>
					{item.from_stock} from stock.
					<button
						type="button"
						class="link-action"
						disabled={busy}
						onclick={() => onstock(item.id, 'return')}
					>
						Put back
					</button>
				</span>
			{/if}
		</p>
	{/if}
	{#if item.prints.length}
		<ul class="mt-2 space-y-1 text-sm">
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
							{p.plate_objects === 1 ? 'object' : 'objects'} on the plate: set its pieces to share the
							plate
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
						{#if p.left_over > 0}
							<span class="basis-full text-xs">
								{p.left_over} left over.
								<button
									type="button"
									class="link-action"
									disabled={busy}
									onclick={() => onstock(item.id, { keep: p.print_id })}
								>
									Keep as stock
								</button>
							</span>
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if counting && write}
		<div class="mt-2 flex flex-wrap items-center gap-2">
			<select
				form=""
				bind:value={printId}
				class="field min-w-0 flex-1 basis-full sm:max-w-80 sm:basis-0"
				aria-label="Print for {item.description}"
			>
				<option value="">Pick a print…</option>
				{#each linkable as p (p.id)}
					<option value={p.id}>{p.name} · {dayOf(printedAt(p))}</option>
				{/each}
			</select>
			<input
				type="number"
				form=""
				min="1"
				step="1"
				placeholder="1"
				bind:value={pieces}
				class="field w-20"
				aria-label={item.plates > 1 ? 'Plates it printed' : 'Pieces it made'}
			/>
			<button
				type="button"
				class="btn-outline font-semibold"
				disabled={busy || !printId}
				onclick={link}
			>
				Count it
			</button>
		</div>
	{/if}
</div>
