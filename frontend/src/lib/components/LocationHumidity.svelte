<script lang="ts">
	// How humid a location is: its newest reading and trend on the locations
	// list, with a dialog to log a reading by hand and look through the past
	// ones. A reading here goes for every spool kept in the place.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { HumidityReading, Location, LocationHumidity as Latest } from '#lib/api/types.ts';
	import { sparkPoints } from '#lib/util/care.ts';
	import {
		dateTime,
		fromLocalInput,
		humidityLevel,
		toLocalInput,
		type HumidityLevel
	} from '#lib/util/format.ts';
	import ConfirmInline from './ConfirmInline.svelte';
	import Modal from './Modal.svelte';

	let {
		location,
		latest,
		onchanged
	}: {
		location: Pick<Location, 'id' | 'name'>;
		latest: Latest | undefined;
		/** After a reading was added or removed. */
		onchanged: () => void;
	} = $props();

	let open = $state(false);
	let readings = $state<HumidityReading[] | null>(null);
	let form = $state({ at: '', pct: null as number | null, temp: null as number | null, note: '' });
	let busy = $state(false);
	let confirmId = $state<string | null>(null);
	let error = $state<string | null>(null);

	async function show() {
		form = { at: toLocalInput(new Date().toISOString()), pct: null, temp: null, note: '' };
		error = null;
		readings = null;
		open = true;
		try {
			readings = await api.locationHumidity(location.id);
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't load the readings.";
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (form.pct === null || Number.isNaN(form.pct)) return;
		busy = true;
		error = null;
		try {
			const r = await api.addLocationHumidity(location.id, {
				measured_at: fromLocalInput(form.at),
				humidity_pct: form.pct,
				temperature_c: form.temp === null || Number.isNaN(form.temp) ? null : form.temp,
				note: form.note.trim() || null
			});
			readings = [r, ...(readings ?? [])].sort((a, b) =>
				b.measured_at.localeCompare(a.measured_at)
			);
			form = { ...form, pct: null, temp: null, note: '' };
			onchanged();
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't save the reading.";
		} finally {
			busy = false;
		}
	}

	async function remove(r: HumidityReading) {
		confirmId = null;
		try {
			await api.deleteHumidity(r.id);
			readings = (readings ?? []).filter((x) => x.id !== r.id);
			onchanged();
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't delete the reading.";
		}
	}

	const points = $derived(latest ? sparkPoints(latest.trend) : '');

	const levelStyles: Record<HumidityLevel, string> = {
		dry: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200',
		ok: 'bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-100',
		humid: 'bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-100'
	};
	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const quiet = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#if latest}
	<button
		type="button"
		class="mt-1 flex max-w-full flex-wrap items-center gap-x-2 gap-y-0.5 rounded-lg text-left text-xs hover:bg-slate-50 dark:hover:bg-slate-800"
		aria-label="Humidity in {location.name}: {latest.humidity_pct}%. Show the readings"
		onclick={show}
	>
		<span
			class="shrink-0 rounded-full px-2 py-0.5 font-semibold tabular-nums {levelStyles[
				humidityLevel(latest.humidity_pct)
			]}"
		>
			{latest.humidity_pct}%
		</span>
		{#if points}
			<svg
				viewBox="0 0 100 30"
				preserveAspectRatio="none"
				class="h-5 w-16 shrink-0 text-orange-600 dark:text-orange-400"
				aria-hidden="true"
			>
				<polyline
					{points}
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					vector-effect="non-scaling-stroke"
				/>
			</svg>
		{/if}
		<span class="text-slate-500 tabular-nums dark:text-slate-400">
			{latest.temperature_c != null ? `${latest.temperature_c}°C · ` : ''}{dateTime(
				latest.measured_at
			)}
		</span>
	</button>
{:else}
	<button
		type="button"
		class="mt-0.5 text-xs font-medium text-orange-700 dark:text-orange-400"
		onclick={show}
	>
		+ Humidity reading
	</button>
{/if}

<Modal bind:open title="Humidity in {location.name}">
	<p class="text-sm text-slate-600 dark:text-slate-400">
		A reading here goes for every spool kept in {location.name} and in the places inside it. A sensor
		can send them too: see "Sensors over MQTT" under Notifications.
	</p>
	<form
		onsubmit={save}
		class="mt-3 grid grid-cols-2 gap-3 rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800/50 dark:ring-slate-800"
	>
		<label class="col-span-2">
			<span class={label}>When</span>
			<input type="datetime-local" bind:value={form.at} class={input} required />
		</label>
		<label>
			<span class={label}>Humidity (%) *</span>
			<input
				type="number"
				inputmode="decimal"
				min="0"
				max="100"
				step="0.1"
				bind:value={form.pct}
				class={input}
				required
			/>
		</label>
		<label>
			<span class={label}>Temperature (°C)</span>
			<input
				type="number"
				inputmode="decimal"
				min="-40"
				max="150"
				step="0.1"
				bind:value={form.temp}
				class={input}
			/>
		</label>
		<label class="col-span-2">
			<span class={label}>Note</span>
			<input type="text" bind:value={form.note} class={input} />
		</label>
		<div class="col-span-2 flex justify-end">
			<button
				type="submit"
				disabled={busy}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
			>
				{busy ? 'Saving…' : 'Add reading'}
			</button>
		</div>
	</form>
	{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

	{#if readings === null && !error}
		<p class="mt-3 text-sm text-slate-500 dark:text-slate-400">Loading…</p>
	{:else if readings && !readings.length}
		<p class="mt-3 text-sm text-slate-500 dark:text-slate-400">No readings yet.</p>
	{:else if readings}
		<ul class="mt-3 divide-y divide-slate-100 text-sm dark:divide-slate-800">
			{#each readings.slice(0, 30) as r (r.id)}
				<li class="flex items-center justify-between gap-2 py-1.5">
					<span class="min-w-0">
						<span class="font-medium tabular-nums">{r.humidity_pct}%</span>
						{#if r.temperature_c != null}
							<span class="text-slate-500 tabular-nums dark:text-slate-400">
								· {r.temperature_c}°C
							</span>
						{/if}
						<span class="block truncate {quiet}">
							{dateTime(r.measured_at)}{r.note ? ` · ${r.note}` : ''}
						</span>
					</span>
					{#if confirmId === r.id}
						<ConfirmInline onconfirm={() => remove(r)} oncancel={() => (confirmId = null)} />
					{:else}
						<button
							type="button"
							class="shrink-0 rounded px-2 py-1 text-xs font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
							onclick={() => (confirmId = r.id)}
							aria-label="Delete the {r.humidity_pct}% reading"
						>
							Delete
						</button>
					{/if}
				</li>
			{/each}
		</ul>
		{#if readings.length > 30}
			<p class="mt-1 {quiet}">Showing the latest 30 of {readings.length}.</p>
		{/if}
	{/if}
</Modal>
