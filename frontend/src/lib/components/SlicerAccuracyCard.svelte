<script lang="ts">
	import type { SlicerAccuracy } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';

	let { report }: { report: SlicerAccuracy } = $props();

	/** "+6%", "-3%" or "0%". */
	function signed(p: number): string {
		return `${p > 0 ? '+' : ''}${p}%`;
	}

	const muted = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<section class="card">
	<div class="mb-1 flex flex-wrap items-baseline justify-between gap-2">
		<h2 class="stat-label">Slicer accuracy</h2>
		{#if report.total.percent != null}
			<span class="text-sm tabular-nums">
				Overall {signed(report.total.percent)}
				<span class={muted}>· {report.total.weigh_ins} weigh-ins</span>
			</span>
		{/if}
	</div>
	<p class="mb-3 {muted}">
		A spool weighed before and after prints, with nothing else in between: what the slicer said
		against what the scale saw. Under 20 g is left out, and so are readings that can't be right.
	</p>
	{#if report.rows.length}
		<ul class="space-y-2">
			{#each report.rows as r (r.filament_id + (r.printer_id ?? ''))}
				<li class="text-sm">
					<div class="flex items-baseline justify-between gap-2">
						<span class="flex min-w-0 items-baseline gap-1.5">
							{#if r.color_hex}
								<span
									class="size-2.5 shrink-0 rounded-full border border-slate-300 dark:border-line-strong"
									style="background: {r.color_hex}"
									aria-hidden="true"
								></span>
							{/if}
							<span class="truncate font-medium">{r.name}</span>
							<span class="shrink-0 {muted}">· {r.printer_name ?? 'No single printer'}</span>
						</span>
						<span class="shrink-0 font-semibold tabular-nums">{signed(r.percent)}</span>
					</div>
					<p class="tabular-nums {muted}">
						slicer {grams(r.slicer_g)}, scale {grams(r.scale_g)} ({r.weigh_ins} weigh-ins)
					</p>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="text-sm text-slate-500 dark:text-slate-400">
			Nothing to compare in these months. Weigh a spool before and after a few prints.
		</p>
	{/if}
	{#if report.skipped > 0}
		<p class="mt-2 {muted}">{report.skipped} skipped as implausible.</p>
	{/if}
</section>
