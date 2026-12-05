<script lang="ts">
	// Putting one or more spools in the dryer: how hot, for how long, and in
	// which dryer. The spools are set to drying, and come back to active when
	// the time is up or you end it.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { DryingSession, Equipment } from '#lib/api/types.ts';
	import { isDryer } from '#lib/util/care.ts';
	import Modal from './Modal.svelte';

	let {
		open = $bindable(false),
		spools,
		onstarted
	}: {
		open: boolean;
		/** The spools going in. */
		spools: { id: string; name: string }[];
		onstarted: (sessions: DryingSession[]) => void;
	} = $props();

	let temperature = $state<number | null>(null);
	let hours = $state<number | null>(null);
	let dryerId = $state('');
	let note = $state('');
	let dryers = $state<Equipment[]>([]);
	let suggested = $state<{ temperature_c: number | null; planned_min: number | null } | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		if (!open) return;
		const ids = spools.map((s) => s.id);
		temperature = null;
		hours = null;
		dryerId = '';
		note = '';
		error = null;
		suggested = null;
		api
			.equipment()
			.then((all) => {
				dryers = all.filter(isDryer);
				// With one dryer there is nothing to choose.
				if (dryers.length === 1) dryerId = dryers[0].id;
			})
			.catch(() => (dryers = []));
		// For one spool, start from what its filament says.
		if (ids.length === 1) {
			api
				.spoolDrying(ids[0])
				.then((d) => {
					suggested = d.suggested;
					temperature ??= d.suggested.temperature_c;
					if (hours == null && d.suggested.planned_min != null) {
						hours = Math.round((d.suggested.planned_min / 60) * 10) / 10;
					}
				})
				.catch(() => {});
		}
	});

	async function start(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const h = Number(hours);
			const sessions = await api.startDrying({
				spool_ids: spools.map((s) => s.id),
				temperature_c: temperature == null || String(temperature) === '' ? null : temperature,
				planned_min: hours == null || !(h > 0) ? null : Math.round(h * 60),
				dryer_id: dryerId || null,
				note: note.trim() || null
			});
			open = false;
			onstarted(sessions);
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't start drying.";
		} finally {
			busy = false;
		}
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<Modal bind:open title={spools.length === 1 ? 'Dry this spool' : `Dry ${spools.length} spools`}>
	<form onsubmit={start} class="space-y-3">
		<p class="text-sm text-slate-700 dark:text-slate-300">
			{#if spools.length === 1}
				{spools[0].name}
			{:else}
				{spools
					.slice(0, 4)
					.map((s) => s.name)
					.join(', ')}{spools.length > 4 ? ` and ${spools.length - 4} more` : ''}
			{/if}
		</p>
		<div class="grid grid-cols-2 gap-3">
			<label>
				<span class={label}>Temperature (°C)</span>
				<input
					type="number"
					inputmode="numeric"
					min="20"
					max="150"
					step="1"
					placeholder={spools.length > 1 ? 'From the filament' : ''}
					bind:value={temperature}
					class={input}
				/>
			</label>
			<label>
				<span class={label}>Hours</span>
				<input
					type="number"
					inputmode="decimal"
					min="0.1"
					max="168"
					step="0.1"
					placeholder={spools.length > 1 ? 'From the filament' : ''}
					bind:value={hours}
					class={input}
				/>
			</label>
		</div>
		<p class={hint}>
			{#if spools.length > 1}
				Leave these empty to use what each spool's filament or material says.
			{:else if suggested && (suggested.temperature_c != null || suggested.planned_min != null)}
				Filled in from what the filament or its material says. Change them if you dry differently.
			{:else}
				With hours filled in, the spool goes back to active on its own when the time is up. Without,
				it dries until you end it.
			{/if}
		</p>
		{#if dryers.length}
			<label class="block">
				<span class={label}>Dryer</span>
				<select bind:value={dryerId} class={input}>
					<option value="">Not said</option>
					{#each dryers as d (d.id)}<option value={d.id}>{d.name}</option>{/each}
				</select>
			</label>
		{:else}
			<p class={hint}>
				Add your dryer on the Equipment page, with "dryer" in its name or kind, to pick it here.
			</p>
		{/if}
		<label class="block">
			<span class={label}>Note</span>
			<input type="text" maxlength="500" bind:value={note} class={input} />
		</label>
		{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
		<div class="flex justify-end gap-2 pt-1">
			<button
				type="button"
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
				onclick={() => (open = false)}
			>
				Cancel
			</button>
			<button
				type="submit"
				disabled={busy || !spools.length}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
			>
				{busy ? 'Starting…' : 'Start drying'}
			</button>
		</div>
	</form>
</Modal>
