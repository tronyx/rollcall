<script lang="ts">
	// Putting one or more spools in the dryer: how hot, for how long, and in
	// which dryer. The spools are set to drying, and come back to active when
	// the time is up or you end it.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Dryer, DryingSession } from '#lib/api/types.ts';
	import { prefillSlots } from '#lib/util/dryers.ts';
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
		/** For one spool going into `dryerId`: the slot to start with. */
		slot?: number;
		onstarted: (sessions: DryingSession[]) => void;
	} = $props();

	let temperature = $state<number | null>(null);
	let hours = $state<number | null>(null);
	// No planned time: it dries until someone ends it, whatever the filament says.
	let untilStopped = $state(false);
	let dryerId = $state('');
	let note = $state('');
	let dryers = $state<Dryer[]>([]);
	// The slot each spool goes in, by spool id; null for none.
	let picks = $state<Record<string, number | null>>({});
	let suggested = $state<{ temperature_c: number | null; planned_min: number | null } | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		if (!open) return;
		const ids = spools.map((s) => s.id);
		temperature = null;
		hours = null;
		untilStopped = false;
		dryerId = startDryer ?? '';
		note = '';
		error = null;
		suggested = null;
		picks = {};
		api
			.dryers()
			.then((all) => {
				dryers = all;
				// With one dryer there is nothing to choose.
				if (!dryerId && dryers.length === 1) dryerId = dryers[0].id;
				fillSlots();
			})
			.catch(() => (dryers = []));
		// For one spool, start from what its filament says.
		if (ids.length === 1) {
			api
				.spoolDrying(ids[0])
				.then((d) => {
					suggested = d.suggested;
					temperature ??= d.suggested.temperature_c;
					if (!untilStopped && hours == null) hours = suggestedHours();
				})
				.catch(() => {});
		}
	});

	/** The filament's drying time in hours, to one decimal, when it has one. */
	function suggestedHours(): number | null {
		const min = suggested?.planned_min;
		return min == null ? null : Math.round((min / 60) * 10) / 10;
	}

	async function start(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const h = Number(hours);
			// Hours left empty: each spool's filament (or material) says.
			const timed = !untilStopped && hours != null && h > 0;
			const sessions = await api.startDrying({
				spool_ids: spools.map((s) => s.id),
				temperature_c: temperature == null || String(temperature) === '' ? null : temperature,
				planned_min: timed ? Math.round(h * 60) : null,
				...(untilStopped ? { until_stopped: true } : {}),
				dryer_id: dryerId || null,
				slots: dryer ? slotsChosen() : undefined,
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

	const dryer = $derived(dryers.find((d) => d.id === dryerId) ?? null);
	/** The slots with something drying in them now. */
	const taken = $derived(new Set(dryer?.drying.map((s) => s.slot) ?? []));

	/**
	 * Each spool in the next free slot of the dryer picked. One spool going
	 * into the dryer it was asked for starts in the slot asked for.
	 */
	function fillSlots() {
		const ids = spools.map((s) => s.id);
		if (!dryer) picks = {};
		else if (slot != null && ids.length === 1 && dryerId === startDryer) picks = { [ids[0]]: slot };
		else picks = prefillSlots(ids, dryer);
	}

	/** The slots the other spools in the dialog are picked for. */
	function pickedByOthers(id: string): Set<number> {
		return new Set(
			spools.flatMap((s) => {
				const n = picks[s.id];
				return s.id === id || n == null ? [] : [n];
			})
		);
	}

	/** The slots a spool can still go in: nothing drying there, and not picked for another. */
	function freeFor(id: string): number[] {
		if (!dryer) return [];
		const others = pickedByOthers(id);
		return Array.from({ length: dryer.slots }, (_, i) => i + 1).filter(
			(n) => !taken.has(n) && !others.has(n)
		);
	}

	/** The slots picked, for the spools that have one; the server fills in the rest or says why not. */
	function slotsChosen() {
		const chosen = spools.flatMap((s) => {
			const n = picks[s.id];
			return n == null ? [] : [{ spool_id: s.id, slot: n }];
		});
		return chosen.length ? chosen : undefined;
	}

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
					placeholder={spools.length > 1 && !untilStopped ? 'From the filament' : ''}
					bind:value={hours}
					disabled={untilStopped}
					class="field mt-1 w-full"
				/>
			</label>
		</div>
		<label class="flex items-center gap-2 text-sm">
			<input
				type="checkbox"
				class="size-4 accent-accent-600"
				bind:checked={untilStopped}
				onchange={() => {
					// Unticked, Hours starts again from the filament, as it did.
					hours = untilStopped ? null : suggestedHours();
				}}
			/>
			Until I stop it
		</label>
		<p class={hint}>
			{#if untilStopped}
				No time is set: {spools.length > 1 ? 'they dry' : 'it dries'} until you end it.
			{:else if spools.length > 1}
				Leave these empty to use what each spool's filament or material says.
			{:else if suggested && (suggested.temperature_c != null || suggested.planned_min != null)}
				Filled in from what the filament or its material says. Change them if you dry differently.
			{:else}
				With hours filled in, the spool goes back to active on its own when the time is up. Left
				empty, it takes its filament's drying time, or dries until you end it when there is none.
			{/if}
		</p>
		{#if dryers.length}
			<label class="block">
				<span class="field-label">Dryer</span>
				<select
					bind:value={dryerId}
					onchange={(e) => {
						dryerId = e.currentTarget.value;
						fillSlots();
					}}
					class="field mt-1 w-full"
				>
					<option value="">Not said</option>
					{#each dryers as d (d.id)}<option value={d.id}>{d.name}</option>{/each}
				</select>
			</label>
			{#if dryer}
				<div class="grid grid-cols-2 gap-3">
					{#each spools as s (s.id)}
						{@const others = pickedByOthers(s.id)}
						<label>
							<span class="field-label truncate">{spools.length === 1 ? 'Slot' : s.name}</span>
							<select
								bind:value={picks[s.id]}
								aria-label="Slot for {s.name}"
								class="field mt-1 w-full"
							>
								<!-- Left at this, the server picks the lowest slot still free. -->
								<option value={null}>
									{freeFor(s.id).length ? 'Next free slot' : 'No free slot'}
								</option>
								{#each { length: dryer.slots }, i (i)}
									<option value={i + 1} disabled={taken.has(i + 1) || others.has(i + 1)}>
										Slot {i + 1}{taken.has(i + 1)
											? ' (in use)'
											: others.has(i + 1)
												? ' (picked)'
												: ''}
									</option>
								{/each}
							</select>
						</label>
					{/each}
				</div>
			{/if}
		{:else}
			<p class={hint}>
				Add your dryer under Dryers on the Printers page (+ Add dryer) to pick it here.
			</p>
		{/if}
		<label class="block">
			<span class="field-label">Note</span>
			<input type="text" maxlength="500" bind:value={note} class="field mt-1 w-full" />
		</label>
		{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
		<div class="flex justify-end gap-2 pt-1">
			<button
				type="button"
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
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
