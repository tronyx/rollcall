<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Material, MaterialDefaults } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { materialCode } from '#lib/util/finish.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	// Admins keep the list of materials: what each one's new filaments start
	// from, how long an open spool of it stays dry, and its code and name.
	// Anyone adds a material by using it on a spool; this is where it is
	// tidied up afterwards.
	let materials = $state<Material[]>([]);
	let editing = $state<string | null>(null);
	let form = $state<(MaterialDefaults & { code: string; family: string }) | null>(null);
	let adding = $state({ code: '', display_name: '' });
	let added = $state<Material | null>(null);
	let confirmId = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let addError = $state<string | null>(null);

	// The order the server lists them in: by family, then code.
	const sorted = (list: Material[]) =>
		[...list].sort((a, b) => a.family.localeCompare(b.family) || a.code.localeCompare(b.code));
	const newCode = $derived(materialCode(adding.code));

	onMount(async () => {
		materials = await api.materials().catch(() => []);
	});

	// The material as its form opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editing !== null && changed(form, opened), 'the material');
	unsaved(() => !!(adding.code.trim() || adding.display_name.trim()), 'the new material');

	function start(m: Material) {
		const { id: _id, filament_count: _count, ...rest } = m;
		form = rest;
		opened = { ...rest };
		editing = m.id;
		confirmId = null;
		error = null;
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (!newCode) {
			addError = 'A code has letters, digits, + and -, such as PLA-WOOD.';
			return;
		}
		busy = true;
		addError = null;
		try {
			const created = await api.createMaterial({
				code: newCode,
				display_name: adding.display_name.trim() || undefined
			});
			materials = sorted([...materials, created]);
			adding = { code: '', display_name: '' };
			added = created;
		} catch (err) {
			addError = err instanceof ApiError ? err.message : 'Could not add the material.';
		} finally {
			busy = false;
		}
	}

	async function remove(m: Material) {
		busy = true;
		error = null;
		try {
			await api.deleteMaterial(m.id);
			materials = materials.filter((x) => x.id !== m.id);
			if (added?.id === m.id) added = null;
			confirmId = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not remove the material.';
		} finally {
			busy = false;
		}
	}

	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) || (v as unknown) === '' ? null : Number(v);

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form || !editing) return;
		const code = materialCode(form.code);
		const family = materialCode(form.family);
		if (!code || !family) {
			error = 'The code and the group have letters, digits, + and -, such as PLA-WOOD.';
			return;
		}
		busy = true;
		error = null;
		try {
			const saved = await api.updateMaterial(editing, {
				code,
				family,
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
			materials = sorted(materials.map((m) => (m.id === saved.id ? saved : m)));
			editing = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the material.';
		} finally {
			busy = false;
		}
	}

	const range = (a: number | null, b: number | null, unit: string) =>
		a == null && b == null ? '—' : a === b || b == null ? `${a}${unit}` : `${a}–${b}${unit}`;
</script>

<h2 class="mb-1 font-semibold">Materials</h2>
<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
	What new filaments of each material start with when a product page leaves it out, and how many
	days an open spool stays dry before Rollcall says it needs drying. A material that isn't here
	joins the list when someone adds a spool of it. You can also add one here, rename it, or remove
	one that no filament uses.
</p>

<form onsubmit={add} class="mb-3 flex flex-wrap items-end gap-3">
	<div class="w-36">
		<span class="flex items-center gap-1">
			<label for="{uid}-materials-code" class="field-label">New material code</label>
			<Help id="materials.code" label="Material code" />
		</span>
		<input
			id="{uid}-materials-code"
			type="text"
			required
			maxlength="24"
			autocapitalize="characters"
			autocomplete="off"
			spellcheck="false"
			placeholder="PLA-WOOD"
			bind:value={adding.code}
			class="field mt-1 w-full uppercase placeholder:normal-case"
		/>
	</div>
	<label class="min-w-40 flex-1">
		<span class="field-label">Name</span>
		<input
			type="text"
			maxlength="100"
			placeholder={newCode ?? 'same as the code'}
			bind:value={adding.display_name}
			class="field mt-1 w-full"
		/>
	</label>
	<button type="submit" disabled={busy} class="btn-primary"> Add </button>
</form>
{#if addError}
	<p class="mb-2 text-sm text-red-600 dark:text-red-400" role="alert">{addError}</p>
{:else if added}
	<p class="mb-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		Added {added.display_name} to the {added.family} group. Use Edit to set what its filaments start with.
	</p>
{/if}

<ul class="divide-y divide-slate-100 text-sm dark:divide-line-soft">
	{#each materials as m (m.id)}
		<li class="py-2">
			{#if editing === m.id && form}
				<form onsubmit={save} class="grid grid-cols-2 gap-3 sm:grid-cols-4">
					<label class="col-span-2">
						<span class="field-label">Name</span>
						<input type="text" bind:value={form.display_name} class="field mt-1 w-full" required />
					</label>
					<label>
						<span class="field-label">Code</span>
						<input
							type="text"
							required
							maxlength="24"
							autocapitalize="characters"
							autocomplete="off"
							spellcheck="false"
							bind:value={form.code}
							class="field mt-1 w-full uppercase"
						/>
					</label>
					<div>
						<span class="flex items-center gap-1">
							<label for="{uid}-materials-group" class="field-label">Group (for filters)</label>
							<Help id="materials.group" label="Group" />
						</span>
						<input
							id="{uid}-materials-group"
							type="text"
							required
							maxlength="24"
							autocapitalize="characters"
							autocomplete="off"
							spellcheck="false"
							bind:value={form.family}
							class="field mt-1 w-full uppercase"
						/>
					</div>
					<div>
						<span class="flex items-center gap-1">
							<label for="{uid}-materials-density" class="field-label">Density (g/cm³)</label>
							<Help id="materials.density" label="Density" />
						</span>
						<input
							id="{uid}-materials-density"
							type="number"
							inputmode="decimal"
							step="0.01"
							min="0.01"
							bind:value={form.density_g_cm3}
							class="field mt-1 w-full"
						/>
					</div>
					<div>
						<span class="flex items-center gap-1">
							<label for="{uid}-materials-dryAfter" class="field-label">
								Dry after (days open)
							</label>
							<Help id="materials.dryAfter" label="Dry after" />
						</span>
						<input
							id="{uid}-materials-dryAfter"
							type="number"
							inputmode="numeric"
							step="1"
							min="1"
							placeholder="never"
							bind:value={form.dry_after_days}
							class="field mt-1 w-full"
						/>
					</div>
					{#each [['Nozzle min (°C)', 'default_nozzle_temp_min_c'], ['Nozzle max (°C)', 'default_nozzle_temp_max_c'], ['Bed min (°C)', 'default_bed_temp_min_c'], ['Bed max (°C)', 'default_bed_temp_max_c'], ['Drying (°C)', 'default_drying_temp_c'], ['Drying (min)', 'default_drying_time_min']] as const as [name, key] (key)}
						<label>
							<span class="field-label">{name}</span>
							<input
								type="number"
								inputmode="numeric"
								step="1"
								bind:value={form[key]}
								class="field mt-1 w-full"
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
							class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-line-strong"
							onclick={() => (editing = null)}
						>
							Cancel
						</button>
						<button type="submit" disabled={busy} class="btn-primary"> Save </button>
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
							{m.display_name === m.code ? '' : `${m.code} · `}{m.filament_count === 0
								? 'not used'
								: `${m.filament_count} ${m.filament_count === 1 ? 'filament' : 'filaments'}`} · Nozzle
							{range(m.default_nozzle_temp_min_c, m.default_nozzle_temp_max_c, '°C')} · Bed
							{range(m.default_bed_temp_min_c, m.default_bed_temp_max_c, '°C')} · Dry after {m.dry_after_days
								? `${m.dry_after_days} days`
								: 'never'}
						</p>
					</div>
					{#if confirmId === m.id}
						<ConfirmInline
							message="Remove {m.display_name}?"
							confirm="Remove"
							{busy}
							onconfirm={() => remove(m)}
							oncancel={() => (confirmId = null)}
						/>
					{:else}
						<button
							type="button"
							class="link-action rounded px-2 py-2"
							aria-label="Edit {m.display_name}"
							disabled={editing !== null}
							onclick={() => start(m)}
						>
							Edit
						</button>
						{#if m.filament_count === 0}
							<button
								type="button"
								class="rounded px-2 py-2 text-sm font-semibold text-slate-500 dark:text-slate-400"
								aria-label="Remove {m.display_name}"
								disabled={editing !== null}
								onclick={() => {
									confirmId = m.id;
									error = null;
								}}
							>
								Remove
							</button>
						{/if}
					{/if}
				</div>
				{#if error && confirmId === m.id}
					<p class="mt-1 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
				{/if}
			{/if}
		</li>
	{/each}
</ul>
