<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Material, MaterialDefaults } from '#lib/api/types.ts';
	import { onMount } from 'svelte';

	// Admins set what each material's new filaments start from, and how long
	// an open spool of it stays dry.
	let materials = $state<Material[]>([]);
	let editing = $state<string | null>(null);
	let form = $state<MaterialDefaults | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		materials = await api.materials().catch(() => []);
	});

	function start(m: Material) {
		const { id: _id, code: _code, family: _family, ...rest } = m;
		form = rest;
		editing = m.id;
		error = null;
	}

	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) || (v as unknown) === '' ? null : Number(v);

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form || !editing) return;
		busy = true;
		error = null;
		try {
			const saved = await api.updateMaterial(editing, {
				display_name: form.display_name,
				is_abrasive: form.is_abrasive,
				density_g_cm3: num(form.density_g_cm3),
				default_drying_temp_c: num(form.default_drying_temp_c),
				default_drying_time_min: num(form.default_drying_time_min),
				default_nozzle_temp_min_c: num(form.default_nozzle_temp_min_c),
				default_nozzle_temp_max_c: num(form.default_nozzle_temp_max_c),
				default_bed_temp_min_c: num(form.default_bed_temp_min_c),
				default_bed_temp_max_c: num(form.default_bed_temp_max_c),
				dry_after_days: num(form.dry_after_days)
			});
			materials = materials.map((m) => (m.id === saved.id ? saved : m));
			editing = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the material.';
		} finally {
			busy = false;
		}
	}

	const range = (a: number | null, b: number | null, unit: string) =>
		a == null && b == null ? '—' : a === b || b == null ? `${a}${unit}` : `${a}–${b}${unit}`;
	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const link = 'text-sm font-semibold text-orange-700 dark:text-orange-400';
</script>

<h2 class="mb-1 font-semibold">Materials</h2>
<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
	What new filaments of each material start with when a product page leaves it out, and how many
	days an open spool stays dry before Rollcall says it needs drying.
</p>

<ul class="divide-y divide-slate-100 text-sm dark:divide-slate-800">
	{#each materials as m (m.id)}
		<li class="py-2">
			{#if editing === m.id && form}
				<form onsubmit={save} class="grid grid-cols-2 gap-3 sm:grid-cols-4">
					<label class="col-span-2">
						<span class={label}>Name ({m.code})</span>
						<input type="text" bind:value={form.display_name} class={input} required />
					</label>
					<label>
						<span class={label}>Density (g/cm³)</span>
						<input
							type="number"
							inputmode="decimal"
							step="0.01"
							min="0.01"
							bind:value={form.density_g_cm3}
							class={input}
						/>
					</label>
					<label>
						<span class={label}>Dry after (days open)</span>
						<input
							type="number"
							inputmode="numeric"
							step="1"
							min="1"
							placeholder="never"
							bind:value={form.dry_after_days}
							class={input}
						/>
					</label>
					{#each [['Nozzle min (°C)', 'default_nozzle_temp_min_c'], ['Nozzle max (°C)', 'default_nozzle_temp_max_c'], ['Bed min (°C)', 'default_bed_temp_min_c'], ['Bed max (°C)', 'default_bed_temp_max_c'], ['Drying (°C)', 'default_drying_temp_c'], ['Drying (min)', 'default_drying_time_min']] as const as [name, key] (key)}
						<label>
							<span class={label}>{name}</span>
							<input
								type="number"
								inputmode="numeric"
								step="1"
								bind:value={form[key]}
								class={input}
							/>
						</label>
					{/each}
					<label class="col-span-2 flex items-center gap-2 self-end py-2">
						<input
							type="checkbox"
							bind:checked={form.is_abrasive}
							class="size-4 accent-orange-600"
						/>
						Abrasive (needs a hardened nozzle)
					</label>
					<div class="col-span-2 flex justify-end gap-2 sm:col-span-4">
						<button
							type="button"
							class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
							onclick={() => (editing = null)}
						>
							Cancel
						</button>
						<button
							type="submit"
							disabled={busy}
							class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
						>
							Save
						</button>
					</div>
					{#if error}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
							{error}
						</p>{/if}
				</form>
			{:else}
				<div class="flex items-center gap-3">
					<div class="min-w-0 flex-1">
						<p class="font-medium">
							{m.display_name}
							{#if m.is_abrasive}<span
									class="ml-1 rounded-full px-2 py-0.5 text-xs font-medium ring-1 ring-slate-400"
								>
									abrasive
								</span>{/if}
						</p>
						<p class="truncate text-xs text-slate-500 dark:text-slate-400">
							Nozzle {range(m.default_nozzle_temp_min_c, m.default_nozzle_temp_max_c, '°C')} · Bed
							{range(m.default_bed_temp_min_c, m.default_bed_temp_max_c, '°C')} · Dry after {m.dry_after_days
								? `${m.dry_after_days} days`
								: 'never'}
						</p>
					</div>
					<button
						type="button"
						class="{link} rounded px-2 py-2"
						aria-label="Edit {m.display_name}"
						disabled={editing !== null}
						onclick={() => start(m)}
					>
						Edit
					</button>
				</div>
			{/if}
		</li>
	{/each}
</ul>
