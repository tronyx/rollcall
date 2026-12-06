<script lang="ts">
	import type { ToolNozzle } from '#lib/api/types.ts';

	/**
	 * The nozzles of a printer's tools after the first: one row for each,
	 * for an IDEX printer or a tool changer. Most printers have none.
	 */
	let { nozzles = $bindable() }: { nozzles: ToolNozzle[] } = $props();

	/** As many tools as the server takes: T0 is the printer's own nozzle. */
	const MOST = 15;

	function add() {
		const taken = new Set(nozzles.map((n) => n.tool));
		let tool = 1;
		while (taken.has(tool)) tool += 1;
		const last = nozzles.at(-1)?.diameter_mm;
		nozzles = [...nozzles, { tool, diameter_mm: last ?? 0.4 }].sort((a, b) => a.tool - b.tool);
	}

	const input =
		'w-24 rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
</script>

<div class="col-span-2">
	{#if nozzles.length > 0}
		<p class="text-xs font-medium text-slate-600 dark:text-slate-300">
			Nozzles on the other tools (mm)
		</p>
		<ul class="mt-1 space-y-2">
			{#each nozzles as n (n.tool)}
				<li class="flex items-center gap-2 text-sm">
					<label class="flex items-center gap-2">
						<span class="w-8 font-medium">T{n.tool}</span>
						<input
							type="number"
							inputmode="decimal"
							step="0.05"
							min="0.1"
							max="9.95"
							required
							bind:value={n.diameter_mm}
							aria-label="Nozzle of tool T{n.tool} in mm"
							class={input}
						/>
					</label>
					<button
						type="button"
						class="rounded px-2 py-2 text-sm text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
						aria-label="Remove the nozzle of tool T{n.tool}"
						onclick={() => (nozzles = nozzles.filter((o) => o.tool !== n.tool))}
					>
						Remove
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	{#if nozzles.length < MOST}
		<button
			type="button"
			class="mt-1 rounded py-2 text-sm font-semibold text-orange-700 dark:text-orange-400"
			onclick={add}
		>
			+ Add a nozzle for {nozzles.length > 0 ? 'another' : 'a second'} tool
		</button>
	{/if}
</div>
