<script lang="ts">
	// The filament the spool is wound with, shared by every spool of it: its
	// details, their edit form, and the reorder alert.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api } from '#lib/api/client.ts';
	import type { Filament, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import FilamentEditForm from '#lib/components/FilamentEditForm.svelte';
	import StockForecastLine from '#lib/components/StockForecastLine.svelte';
	import ShareFilament from '#lib/components/spool/ShareFilament.svelte';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import { finishLabel } from '#lib/util/finish.ts';
	import { range } from '#lib/util/format.ts';
	import { webLink } from '#lib/util/links.ts';

	let { view, spool, filament }: { view: SpoolView; spool: Spool; filament: Filament } = $props();

	// "Keep at least" as typed; a fresh load puts back what is saved.
	let keep = $derived<number | null>(filament.reorder_below);
	let keepSaved = $state(false);
	unsaved(() => changed(keep, filament.reorder_below), 'the reorder alert');

	async function saveKeep(e: SubmitEvent) {
		e.preventDefault();
		keepSaved = false;
		await view.run('Could not save the reorder alert.', async () => {
			const n = keep === null || Number.isNaN(keep) || keep <= 0 ? null : Math.floor(keep);
			const saved = await api.setReorder(filament.id, n);
			view.filament = saved;
			keep = saved.reorder_below;
			keepSaved = true;
		});
	}

	function filamentSaved(f: Filament) {
		view.filament = f;
		view.editing = null;
		// Names and swatch on the spool come from the filament.
		view.reload();
	}
</script>

<section class="card max-lg:order-1">
	<div class="mb-2 flex items-center justify-between">
		<h2 class="font-semibold">Filament</h2>
		{#if view.editing !== 'filament' && view.isOwner}
			<button
				type="button"
				class="-my-1 rounded px-2 py-1 link-action"
				aria-label="Edit the filament"
				onclick={() => (view.editing = 'filament')}
			>
				Edit
			</button>
		{/if}
	</div>
	{#if view.editing === 'filament'}
		<FilamentEditForm
			{filament}
			materials={view.materials}
			spoolCount={view.sharedCount}
			spoolId={spool.id}
			othersShare={view.sharedCount !== null && view.sharedCount > spool.spool_count}
			onSaved={filamentSaved}
			onCancel={() => (view.editing = null)}
		/>
	{:else}
		<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
			<dt class="text-slate-500 dark:text-slate-400">
				{filament.color_hexes.length > 1 ? 'Colors' : 'Color'}
			</dt>
			<dd class="flex flex-wrap items-center gap-x-3 gap-y-1">
				{#each filament.color_hexes as c, i (i)}
					<span class="inline-flex items-center gap-1">
						<ColorSwatch hex={c} size="xs" />
						<span class="font-mono text-xs">{c}</span>
					</span>
				{:else}
					—
				{/each}
				{#if filament.color_hexes.length > 1}
					<span class="text-slate-500 dark:text-slate-400">
						{filament.multi_color === 'gradient' ? 'changing along the spool' : 'side by side'}
					</span>
				{/if}
			</dd>
			<dt class="text-slate-500 dark:text-slate-400">Finish</dt>
			<dd>{finishLabel(filament.finish) || 'Standard'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Nozzle</dt>
			<dd>{range(filament.nozzle_temp_min_c, filament.nozzle_temp_max_c, '°C') ?? '—'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Bed</dt>
			<dd>{range(filament.bed_temp_min_c, filament.bed_temp_max_c, '°C') ?? '—'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Speed</dt>
			<dd>
				{range(filament.print_speed_min_mm_s, filament.print_speed_max_mm_s, ' mm/s') ?? '—'}
			</dd>
			<dt class="text-slate-500 dark:text-slate-400">Drying</dt>
			<dd>
				{filament.drying_temp_c != null
					? `${filament.drying_temp_c}°C${filament.drying_time_min ? ` for ${filament.drying_time_min} min` : ''}`
					: '—'}
			</dd>
			<dt class="text-slate-500 dark:text-slate-400">TD value</dt>
			<dd>{filament.td_value ?? '—'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Abrasive</dt>
			<dd>
				{spool.is_abrasive ? 'Yes, use a hardened nozzle' : 'No'}{filament.is_abrasive == null
					? ' (from the material)'
					: ''}
			</dd>
			{#if view.isOwner}
				<dt class="text-slate-500 dark:text-slate-400">Reorder</dt>
				<dd>
					<form onsubmit={saveKeep} class="flex flex-wrap items-center gap-2">
						<label class="flex items-center gap-1.5">
							<span>Keep at least</span>
							<input
								type="number"
								inputmode="numeric"
								min="1"
								step="1"
								placeholder="—"
								bind:value={keep}
								class="w-16 rounded-md border-0 bg-white px-2 py-1 text-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-line-strong"
							/>
							<span>spools</span>
						</label>
						<button
							type="submit"
							disabled={view.busy || keep === filament.reorder_below}
							class="text-sm font-semibold text-orange-700 disabled:opacity-40 dark:text-orange-400"
						>
							Save
						</button>
						{#if keepSaved}<span
								class="text-xs text-emerald-700 dark:text-emerald-400"
								role="status"
							>
								Saved.
							</span>{/if}
					</form>
					{#if view.inStock !== null && filament.reorder_below !== null}
						<p
							class="mt-1 text-xs {view.inStock < filament.reorder_below
								? 'font-medium text-amber-800 dark:text-amber-300'
								: 'text-slate-500 dark:text-slate-400'}"
						>
							{view.inStock} in stock{view.inStock < filament.reorder_below
								? ': time to reorder'
								: ''}
						</p>
					{/if}
					<StockForecastLine filamentId={filament.id} stamp={spool.remaining_weight_g} />
				</dd>
			{/if}
			{#if filament.source_url}
				{@const product = webLink(filament.source_url)}
				<dt class="text-slate-500 dark:text-slate-400">Product page</dt>
				<dd class="truncate">
					{#if product}
						<a
							href={product.href}
							target="_blank"
							rel="noopener noreferrer"
							class="tap-pad text-orange-700 hover:underline dark:text-orange-400"
						>
							{product.host}
						</a>
					{:else}
						<!-- Not a web address: shown as it is, never as a link. -->
						<span title={filament.source_url}>{filament.source_url}</span>
					{/if}
				</dd>
			{/if}
		</dl>
		{#if view.sharedCount !== null && view.sharedCount > 1}
			<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
				{view.sharedCount} spools share this filament's details.
			</p>
		{/if}
		{#if view.isOwner}
			<ShareFilament {filament} />
		{/if}
	{/if}
</section>
