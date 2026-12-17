<script lang="ts">
	// Putting one or more spools in the dryer: how hot, for how long, and in
	// which dryer. The spools are set to drying, and come back to active when
	// the time is up or you end it.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Dryer, DryingSession } from '#lib/api/types.ts';
	import Modal from './Modal.svelte';

	let {
		open = $bindable(false),
		spools,
		dryerId: startDryer = undefined,
		slot = undefined,
		onstarted
	}: {
		open: boolean;
		/** The spools going in. */
		spools: { id: string; name: string }[];
		/** The dryer to start with, when it's already known. */
		dryerId?: string;
		/** For one spool going into `dryerId`: which slot it goes in. */
		slot?: number;
		onstarted: (sessions: DryingSession[]) => void;
	} = $props();

	let temperature = $state<number | null>(null);
	let hours = $state<number | null>(null);
	let dryerId = $state('');
	let note = $state('');
	let dryers = $state<Dryer[]>([]);
	let suggested = $state<{ temperature_c: number | null; planned_min: number | null } | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		if (!open) return;
		const ids = spools.map((s) => s.id);
		temperature = null;
		hours = null;
		dryerId = startDryer ?? '';
		note = '';
		error = null;
		suggested = null;
		api
			.dryers()
			.then((all) => {
				dryers = all;
				// With one dryer there is nothing to choose.
				if (!dryerId && dryers.length === 1) dryerId = dryers[0].id;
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
				// The slot asked for, while still in the dryer it is a slot of.
				slots: inSlot ? [{ spool_id: spools[0].id, slot: inSlot }] : undefined,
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

	/** The slot the one spool goes in, while the dryer it was asked for is picked. */
	const inSlot = $derived(
		slot != null && spools.length === 1 && dryerId && dryerId === startDryer ? slot : null
	);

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
				<span class="field-label">Temperature (°C)</span>
				<input
					type="number"
					inputmode="numeric"
					min="20"
					max="150"
					step="1"
					placeholder={spools.length > 1 ? 'From the filament' : ''}
					bind:value={temperature}
					class="field mt-1 w-full"
				/>
			</label>
			<label>
				<span class="field-label">Hours</span>
				<input
					type="number"
					inputmode="decimal"
					min="0.1"
					max="168"
					step="0.1"
					placeholder={spools.length > 1 ? 'From the filament' : ''}
					bind:value={hours}
					class="field mt-1 w-full"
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
				<span class="field-label">Dryer</span>
				<select bind:value={dryerId} class="field mt-1 w-full">
					<option value="">Not said</option>
					{#each dryers as d (d.id)}<option value={d.id}>{d.name}</option>{/each}
				</select>
			</label>
			{#if inSlot}<p class={hint}>It goes in slot {inSlot}.</p>{/if}
		{:else}
			<p class={hint}>Add your dryer on the Equipment page (+ Add dryer) to pick it here.</p>
		{/if}
		<label class="block">
			<span class="field-label">Note</span>
			<input type="text" maxlength="500" bind:value={note} class="field mt-1 w-full" />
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
			<button type="submit" disabled={busy || !spools.length} class="btn-primary">
				{busy ? 'Starting…' : 'Start drying'}
			</button>
		</div>
	</form>
</Modal>
