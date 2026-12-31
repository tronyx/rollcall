<script lang="ts">
	// The filament an order still needs, beside what's on hand and what the
	// shop's other orders need of it. Shows nothing once nothing is left to
	// print.
	import { api } from '#lib/api/client.ts';
	import type { Order, OrderFilament, UncountedReason } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { grams } from '#lib/util/format.ts';

	let { order }: { order: Order } = $props();

	let needs = $state<OrderFilament | null>(null);

	// Read again after every change to the order, and to what's printed of it.
	$effect(() => {
		const { id } = order;
		let stale = false;
		api.orderFilament(id).then(
			(n) => {
				if (!stale) needs = n;
			},
			() => {
				// Unreadable: no figures rather than old ones.
				if (!stale) needs = null;
			}
		);
		return () => {
			stale = true;
		};
	});

	const WHY: Record<UncountedReason, string> = {
		no_model: 'no model chosen',
		not_sliced: 'its model has no sliced 3MF',
		no_filament: 'no filament chosen'
	};
	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#if needs && (needs.filaments.length || needs.uncounted.length)}
	<section class="card" aria-label="Filament">
		<h2 class="mb-2 font-semibold">Filament</h2>
		{#if needs.filaments.length}
			<ul class="space-y-2 text-sm">
				{#each needs.filaments as f (f.filament_id)}
					<li>
						<div class="flex items-center gap-2">
							<ColorSwatch hex={f.color_hex} size="xs" />
							<span class="min-w-0 flex-1 break-words">{f.name}</span>
							<span class="shrink-0 tabular-nums">needs {grams(f.needed_g)}</span>
						</div>
						<p class="pl-6 {hint}">
							{grams(f.on_hand_g)} on hand{#if f.other_orders_g > 0}, {grams(f.other_orders_g)} promised
								to other orders{/if}
						</p>
						{#if f.short_g > 0}
							<p class="pl-6 text-xs font-semibold text-rose-700 dark:text-rose-400">
								{grams(f.short_g)} short
							</p>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
		{#if needs.uncounted.length}
			<p class="{hint} {needs.filaments.length ? 'mt-3' : ''}">Not counted:</p>
			<ul class="list-disc pl-5 {hint}">
				{#each needs.uncounted as u (u.order_item_id)}
					<li class="break-words">{u.description}: {WHY[u.reason]}</li>
				{/each}
			</ul>
		{/if}
		<p class="mt-2 {hint}">
			For the pieces still to print, by what the sliced models take.
			{#if needs.more_colors}
				A model here prints in several filaments; only the item's one is counted.
			{/if}
		</p>
	</section>
{/if}
