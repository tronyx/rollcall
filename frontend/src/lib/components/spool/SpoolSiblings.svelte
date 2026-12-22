<script lang="ts">
	// Your other entries of the same filament.
	import { resolve } from '$app/paths';
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import { spoolPlace } from '#lib/util/shelf.ts';

	let {
		siblings,
		justSplit
	}: {
		siblings: Spool[];
		/** This spool was just taken out of one of them. */
		justSplit: boolean;
	} = $props();
</script>

<section class="card max-lg:order-1">
	<h2 class="mb-2 font-semibold">
		{justSplit ? 'Taken out of' : 'More of this filament'}
	</h2>
	<ul class="divide-y divide-slate-100 text-sm dark:divide-line-soft">
		{#each siblings as o (o.id)}
			<li>
				<a
					href={resolve('/spools/[id]', { id: o.id })}
					class="flex items-center justify-between gap-3 py-2 hover:text-orange-700 dark:hover:text-orange-400"
				>
					<span>
						{o.spool_count > 1 ? `${o.spool_count} spools` : '1 spool'},
						{o.status}{spoolPlace(o) ? ` · ${spoolPlace(o)}` : ''}
					</span>
					<span class="shrink-0 text-slate-500 tabular-nums dark:text-slate-400">
						{grams(o.remaining_weight_g)}
					</span>
				</a>
			</li>
		{/each}
	</ul>
</section>
