<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { PlannedFilament, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { grams } from '#lib/util/format.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount } from 'svelte';

	let {
		projectId,
		spools
	}: {
		projectId: string;
		/** Your spools, for the filaments a plan can pick. */
		spools: Spool[];
	} = $props();

	let planned = $state<PlannedFilament[]>([]);
	let adding = $state(false);
	let filamentId = $state('');
	let amount = $state<number | null>(null);
	unsaved(() => adding && (!!filamentId || amount != null), 'the planned filament');
	let busy = $state(false);
	let error = $state<string | null>(null);

	/** Your own filaments, one each, by name. */
	const choices = $derived.by(() => {
		const seen = new Map<string, Spool>();
		for (const s of spools) {
			if (s.access === 'owner' && !seen.has(s.filament_id)) seen.set(s.filament_id, s);
		}
		return [...seen.values()]
			.filter((s) => !planned.some((p) => p.filament_id === s.filament_id))
			.sort((a, b) => name(a).localeCompare(name(b)));
	});

	function name(f: {
		brand_name: string;
		material_code: string;
		product_name: string | null;
		color_name: string;
	}): string {
		return `${f.brand_name} ${f.product_name ?? f.material_code} ${f.color_name}`;
	}

	const short = $derived(planned.filter((p) => p.short_g > 0));

	async function load() {
		try {
			planned = await api.plannedFilaments(projectId);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the plan.';
		}
	}

	onMount(() => {
		load();
		return onLiveChange(['prints', 'spools', 'projects'], load);
	});

	async function save(plan: { filament_id: string; grams: number }[]) {
		busy = true;
		error = null;
		try {
			planned = await api.setPlannedFilaments(projectId, plan);
			return true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not save the plan.';
			return false;
		} finally {
			busy = false;
		}
	}

	const current = () => planned.map((p) => ({ filament_id: p.filament_id, grams: p.grams }));

	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (!filamentId || !amount || amount <= 0) return;
		if (await save([...current(), { filament_id: filamentId, grams: Number(amount) }])) {
			adding = false;
			filamentId = '';
			amount = null;
		}
	}

	function remove(id: string) {
		save(current().filter((p) => p.filament_id !== id));
	}
</script>

<div class="mt-3 border-t border-slate-200 pt-3 dark:border-line-soft">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<h3 class="text-sm font-semibold">Planned filament</h3>
		{#if !adding}
			<button
				type="button"
				class="rounded px-2 py-1 text-sm font-medium text-orange-700 hover:text-orange-900 dark:text-orange-400 dark:hover:text-orange-300"
				onclick={() => (adding = true)}
			>
				+ Plan a filament
			</button>
		{/if}
	</div>
	{#if short.length}
		<Notice kind="warning" class="mt-2">
			Not enough in stock: {short.map((p) => `${grams(p.short_g)} of ${p.color_name}`).join(', ')}.
		</Notice>
	{/if}
	{#if planned.length}
		<ul class="mt-2 divide-y divide-slate-200 text-sm dark:divide-line-soft">
			{#each planned as p (p.filament_id)}
				<li class="flex items-center gap-2 py-1.5">
					<ColorSwatch hex={p.color_hex} size="sm" label={p.color_name} />
					<span class="min-w-0 flex-1 truncate">{name(p)}</span>
					<span class="text-xs whitespace-nowrap text-slate-500 dark:text-slate-400">
						{grams(p.grams)} planned · {grams(p.used_g)} used · {grams(p.in_stock_g)} in stock
					</span>
					{#if p.short_g > 0}
						<span
							class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900 dark:bg-amber-900/60 dark:text-amber-100"
						>
							{grams(p.short_g)} short
						</span>
					{/if}
					<button
						type="button"
						class="rounded px-1 text-slate-500 hover:text-red-600 disabled:opacity-50 dark:text-slate-400"
						aria-label="Take {p.color_name} off the plan"
						disabled={busy}
						onclick={() => remove(p.filament_id)}
					>
						✕
					</button>
				</li>
			{/each}
		</ul>
	{:else if !adding}
		<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
			Plan the filament this project needs to see whether you have enough before you print.
		</p>
	{/if}
	{#if adding}
		<form class="mt-2 flex flex-wrap items-end gap-2" onsubmit={add}>
			<label class="min-w-48 flex-1">
				<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Filament</span>
				<select
					bind:value={filamentId}
					required
					class="mt-1 w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm dark:border-line-strong dark:bg-slate-900"
				>
					<option value="" disabled>Pick one of yours</option>
					{#each choices as s (s.filament_id)}
						<option value={s.filament_id}>{name(s)}</option>
					{/each}
				</select>
			</label>
			<label class="w-28">
				<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Grams</span>
				<input
					type="number"
					inputmode="decimal"
					min="1"
					step="any"
					required
					bind:value={amount}
					class="mt-1 w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm dark:border-line-strong dark:bg-slate-900"
				/>
			</label>
			<button type="submit" disabled={busy} class="btn-primary px-3 py-1.5"> Add </button>
			<button
				type="button"
				class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-line-strong"
				onclick={() => (adding = false)}
			>
				Cancel
			</button>
		</form>
	{/if}
	{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
</div>
