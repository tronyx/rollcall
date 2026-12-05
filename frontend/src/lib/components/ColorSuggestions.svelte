<script lang="ts">
	import { resolve } from '$app/paths';
	import type { Spool } from '#lib/api/types.ts';
	import { seasonal, suggestions } from '#lib/util/colorAdvice.ts';
	import ColorSwatch from './ColorSwatch.svelte';

	let { spool, all, class: cls = '' }: { spool: Spool; all: Spool[]; class?: string } = $props();

	const schemes = $derived(suggestions(spool, all));
	const seasons = $derived(seasonal(spool, all));
</script>

<!-- Your other spools whose colors go with this one, for prints of more than one color. -->
{#if schemes.length || seasons.length}
	<section class={cls}>
		<h2 class="font-semibold">Colors that go with it</h2>
		<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">
			Your spools of {spool.material_code} and alike, by color wheel scheme.
		</p>
		<div class="space-y-3">
			{#each schemes as s (s.id)}
				<div>
					<h3
						class="mb-1 text-xs font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400"
					>
						{s.label}
					</h3>
					<ul class="flex flex-wrap gap-2">
						{#each s.spools as x (x.id)}
							<li>
								<a
									href={resolve('/spools/[id]', { id: x.id })}
									class="flex items-center gap-2 rounded-full py-1 pr-3 pl-1 text-sm ring-1 ring-slate-200 hover:bg-slate-50 pointer-coarse:min-h-11 dark:ring-slate-700 dark:hover:bg-slate-800"
								>
									<ColorSwatch
										hex={x.color_hex}
										secondary={x.color_hex_secondary}
										label=""
										size="sm"
									/>
									<span>{x.color_name}</span>
									<span class="text-xs text-slate-500 dark:text-slate-400">{x.brand_name}</span>
								</a>
							</li>
						{/each}
					</ul>
				</div>
			{/each}
			{#each seasons as s (s.holiday.id)}
				<div>
					<h3
						class="mb-1 text-xs font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400"
					>
						{s.holiday.name}
					</h3>
					<ul class="flex flex-wrap gap-2">
						{#each s.colors as c (c.hex)}
							<li>
								{#if c.spool}
									<a
										href={resolve('/spools/[id]', { id: c.spool.id })}
										class="flex items-center gap-2 rounded-full py-1 pr-3 pl-1 text-sm ring-1 ring-slate-200 hover:bg-slate-50 pointer-coarse:min-h-11 dark:ring-slate-700 dark:hover:bg-slate-800"
									>
										<ColorSwatch
											hex={c.spool.color_hex}
											secondary={c.spool.color_hex_secondary}
											label=""
											size="sm"
										/>
										<span>{c.spool.color_name}</span>
									</a>
								{:else}
									<span
										class="flex items-center gap-2 rounded-full py-1 pr-3 pl-1 text-sm text-slate-500 ring-1 ring-slate-200 ring-dashed dark:text-slate-400 dark:ring-slate-700"
										title="You don't have a spool of this color"
									>
										<ColorSwatch hex={c.hex} label="" size="sm" />
										<span>not in stock</span>
									</span>
								{/if}
							</li>
						{/each}
					</ul>
				</div>
			{/each}
		</div>
	</section>
{/if}
