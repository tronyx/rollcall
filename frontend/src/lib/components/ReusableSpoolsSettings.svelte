<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewReusableSpool, ReusableSpool } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	// Admins keep the list of reusable spools a refill can go on, with what
	// each weighs empty.
	let spools = $state<ReusableSpool[]>([]);
	let loaded = $state(false);
	let adding = $state<{ name: string; weight_g: number | null }>({ name: '', weight_g: null });
	let editing = $state<string | null>(null);
	let form = $state<{ name: string; weight_g: number | null }>({ name: '', weight_g: null });
	let confirmId = $state<string | null>(null);
	unsaved(() => {
		const s = spools.find((x) => x.id === editing);
		return changed(form, s && { name: s.name, weight_g: Number(s.weight_g) });
	}, 'the reusable spool');
	unsaved(() => !!adding.name.trim() || adding.weight_g != null, 'the new reusable spool');
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		spools = await api.reusableSpools().catch(() => []);
		loaded = true;
	});

	const byName = (list: ReusableSpool[]) =>
		[...list].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));

	function body(f: { name: string; weight_g: number | null }): NewReusableSpool | null {
		const w = Number(f.weight_g);
		if (!f.name.trim() || f.weight_g == null || Number.isNaN(w)) return null;
		return { name: f.name.trim(), weight_g: w };
	}

	async function run(f: () => Promise<void>, fallback: string) {
		busy = true;
		error = null;
		try {
			await f();
		} catch (err) {
			error = err instanceof ApiError ? err.message : fallback;
		} finally {
			busy = false;
		}
	}

	function add(e: SubmitEvent) {
		e.preventDefault();
		const b = body(adding);
		if (!b) return;
		run(async () => {
			const created = await api.createReusableSpool(b);
			spools = byName([...spools, created]);
			adding = { name: '', weight_g: null };
		}, 'Could not add it.');
	}

	function save(e: SubmitEvent) {
		e.preventDefault();
		const b = body(form);
		if (!b || !editing) return;
		const id = editing;
		run(async () => {
			const saved = await api.updateReusableSpool(id, b);
			spools = byName(spools.map((s) => (s.id === id ? saved : s)));
			editing = null;
		}, 'Could not save it.');
	}

	function remove(id: string) {
		run(async () => {
			await api.deleteReusableSpool(id);
			spools = spools.filter((s) => s.id !== id);
			confirmId = null;
		}, 'Could not delete it.');
	}
</script>

<h2 class="mb-1 font-semibold">Reusable spools</h2>
<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">
	The spools you put refills on, and what each weighs empty. When you add a refill, picking its
	spool fills in the weight, so weigh-ins come out right. The weights that come with Rollcall are
	typical ones; a maker can change its spools, so weigh one of yours and correct it here if it
	differs.
</p>

{#if loaded && !spools.length}
	<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">None yet. Add the first below.</p>
{/if}
<ul class="divide-y divide-slate-100 text-sm dark:divide-line-soft">
	{#each spools as s (s.id)}
		<li class="py-2">
			{#if editing === s.id}
				<form onsubmit={save} class="flex flex-wrap items-end gap-3">
					<label class="min-w-48 flex-1">
						<span class="field-label">Name</span>
						<input
							type="text"
							required
							maxlength="200"
							bind:value={form.name}
							class="field mt-1 w-full"
						/>
					</label>
					<div class="w-32">
						<span class="flex items-center gap-1">
							<label for="{uid}-reusable-weight" class="field-label">Empty weight (g)</label>
							<Help id="reusable.weight" label="Empty weight" />
						</span>
						<input
							id="{uid}-reusable-weight"
							type="number"
							inputmode="decimal"
							required
							min="0"
							max="10000"
							step="0.1"
							bind:value={form.weight_g}
							class="field mt-1 w-full"
						/>
					</div>
					<button type="submit" disabled={busy} class="btn-primary">Save</button>
					<button type="button" class="link-action" onclick={() => (editing = null)}>Cancel</button>
				</form>
			{:else}
				<div class="flex flex-wrap items-center gap-3">
					<span class="min-w-0 flex-1 font-medium">{s.name}</span>
					<span class="text-slate-500 tabular-nums dark:text-slate-400">
						{Number(s.weight_g)} g
					</span>
					{#if confirmId === s.id}
						<ConfirmInline
							message="Delete {s.name}? Refills keep the weight they have."
							{busy}
							onconfirm={() => remove(s.id)}
							oncancel={() => (confirmId = null)}
						/>
					{:else}
						<button
							type="button"
							class="link-action"
							onclick={() => {
								editing = s.id;
								form = { name: s.name, weight_g: Number(s.weight_g) };
								error = null;
							}}
						>
							Edit
						</button>
						<button
							type="button"
							class="text-sm font-semibold text-slate-500 dark:text-slate-400"
							onclick={() => (confirmId = s.id)}
						>
							Delete
						</button>
					{/if}
				</div>
			{/if}
		</li>
	{/each}
</ul>

<form onsubmit={add} class="mt-3 flex flex-wrap items-end gap-3">
	<label class="min-w-48 flex-1">
		<span class="field-label">Spool</span>
		<input
			type="text"
			required
			maxlength="200"
			placeholder="Bambu Lab reusable spool"
			bind:value={adding.name}
			class="field mt-1 w-full"
		/>
	</label>
	<div class="w-32">
		<span class="flex items-center gap-1">
			<label for="{uid}-reusable-weight-2" class="field-label">Empty weight (g)</label>
			<Help id="reusable.weight" label="Empty weight" />
		</span>
		<input
			id="{uid}-reusable-weight-2"
			type="number"
			inputmode="decimal"
			required
			min="0"
			max="10000"
			step="0.1"
			bind:value={adding.weight_g}
			class="field mt-1 w-full"
		/>
	</div>
	<button type="submit" disabled={busy} class="btn-primary">Add</button>
</form>
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
