<script lang="ts">
	// What a label said, and the catalog entries that may be its filament:
	// pick one, or add a new filament from the label.
	import type { CatalogEntry, CatalogSize, ParseDraft } from '#lib/api/types.ts';
	import { catalogName } from '#lib/util/catalog.ts';
	import { labelSize } from '#lib/util/labelMatch.ts';
	import ColorSwatch from './ColorSwatch.svelte';

	let {
		draft: d,
		found,
		onpick,
		onnew,
		onback
	}: {
		/** What the label said. */
		draft: ParseDraft;
		found: CatalogEntry[];
		onpick: (e: CatalogEntry, size: CatalogSize | null) => void;
		/** None of them: a new filament, from the label. */
		onnew: () => void;
		onback: () => void;
	} = $props();
</script>

<div class="space-y-4 p-4">
	<p class="text-sm">
		The label says
		<span class="font-medium">
			{[d.brand_name, d.product_name || d.material_code, d.color_name].filter(Boolean).join(' · ')}
		</span>{#if d.lot_number}, lot {d.lot_number}{/if}. These are in the catalog. Pick the one it
		is, and the lot number comes along.
	</p>
	<ul
		class="divide-y divide-slate-200 rounded-xl bg-white ring-1 ring-slate-200 dark:divide-line-soft dark:bg-slate-800 dark:ring-line-strong"
	>
		{#each found as e, i (i)}
			<li class="flex items-start gap-3 px-3 py-2">
				<ColorSwatch of={e} size="sm" label="{e.color_name} swatch" />
				<div class="min-w-0 flex-1">
					<button
						type="button"
						class="block text-left text-sm hover:underline"
						onclick={() => onpick(e, labelSize(e, d))}
					>
						<span class="font-medium">{e.color_name}</span>
						<span class="text-slate-500 dark:text-slate-400">
							· {e.brand_name}
							{e.product_name}{e.discontinued ? ' · discontinued' : ''} · {catalogName(e.source)}
						</span>
					</button>
				</div>
			</li>
		{/each}
	</ul>
	<div class="flex flex-col gap-2 sm:flex-row-reverse">
		<button type="button" class="btn-primary py-2.5 text-base" onclick={onnew}>
			None of these: add a new filament from the label
		</button>
		<button
			type="button"
			class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-line-strong"
			onclick={onback}
		>
			Back
		</button>
	</div>
</div>
