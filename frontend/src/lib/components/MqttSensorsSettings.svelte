<script lang="ts">
	// Sensors read from the server's MQTT broker: a hygrometer in a dry box
	// or with one spool, or a scale that weighs a spool.
	import Notice from '#lib/components/Notice.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Location, MqttInput, Spool } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { sortByName } from '#lib/util/prints.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount } from 'svelte';

	let { locations }: { locations: Location[] } = $props();

	let inputs = $state<MqttInput[]>([]);
	let broker = $state(false);
	let spools = $state<Spool[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let confirmDelete = $state<string | null>(null);

	let open = $state(false);
	let topic = $state('');
	let kind = $state<'humidity' | 'scale'>('humidity');
	// A hygrometer sits with one spool, or in a place with every spool there.
	let where = $state<'location' | 'spool'>('location');
	let spoolId = $state<string | null>(null);
	let locationId = $state('');

	// Only your own places: a shared one is its owner's to wire up.
	const mine = $derived(locations.filter((l) => l.access === 'owner'));

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	async function load() {
		const r = await api.mqttInputs();
		broker = r.broker;
		inputs = r.inputs;
	}

	onMount(() => {
		(async () => {
			try {
				await load();
			} catch (e) {
				error = message(e, 'Could not load the sensors.');
			} finally {
				loading = false;
			}
		})();
		// A reading that came in shows as the topic's last result.
		return onLiveChange(['spools'], () => {
			if (inputs.length) load().catch(() => {});
		});
	});

	async function startNew() {
		topic = '';
		kind = 'humidity';
		where = mine.length ? 'location' : 'spool';
		spoolId = null;
		locationId = '';
		open = true;
		error = null;
		if (!spools.length) spools = sortByName(await api.spools().catch(() => []));
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		const forSpool = kind === 'scale' || where === 'spool';
		try {
			const made = await api.createMqttInput({
				topic: topic.trim(),
				kind,
				spool: forSpool ? spoolId : null,
				location_id: forSpool ? null : locationId || null
			});
			inputs = [...inputs, made];
			open = false;
		} catch (err) {
			error = message(err, 'Could not add the sensor.');
		} finally {
			busy = false;
		}
	}

	async function remove(i: MqttInput) {
		busy = true;
		try {
			await api.deleteMqttInput(i.id);
			inputs = inputs.filter((x) => x.id !== i.id);
		} catch (err) {
			error = message(err, 'Could not remove the sensor.');
		} finally {
			busy = false;
			confirmDelete = null;
		}
	}

	function about(i: MqttInput): string {
		if (i.kind === 'scale')
			return i.target ? `Scale for ${i.target}` : 'Scale; each message names its spool';
		return i.location_id
			? `Humidity for the spools in ${i.target ?? 'a location'}`
			: `Humidity for ${i.target ?? 'a spool'}`;
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const small =
		'rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 disabled:opacity-50 dark:text-slate-400 dark:hover:text-white';
	const pill = (on: boolean) =>
		`rounded-full px-3 py-1.5 text-sm font-medium ${
			on
				? 'bg-orange-700 text-white'
				: 'bg-white text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:bg-slate-900 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'
		}`;
</script>

<div class="mb-2 flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Sensors over MQTT</h2>
	{#if !open}
		<button type="button" onclick={startNew} class="btn-add">+ Add</button>
	{/if}
</div>
<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
	Have a humidity sensor in a dry box, or a scale under a spool, write its readings here by itself.
	Rollcall listens on the server's MQTT broker to the topic the sensor publishes to.
</p>

{#if !loading && !broker}
	<Notice kind="info" class="mb-3">
		No MQTT broker is set up on this server yet, so nothing is heard. An admin turns it on under
		Settings › Email and Home Assistant.
	</Notice>
{/if}
{#if error}
	<Notice kind="error" class="mb-3">{error}</Notice>
{/if}

{#if open}
	<form
		onsubmit={add}
		class="mb-3 space-y-3 rounded-xl bg-slate-50 p-3 ring-1 ring-slate-200 dark:bg-slate-800/50 dark:ring-slate-700"
	>
		<fieldset>
			<legend class={label}>It is a</legend>
			<div class="mt-1 flex flex-wrap gap-1">
				<button
					type="button"
					aria-pressed={kind === 'humidity'}
					class={pill(kind === 'humidity')}
					onclick={() => (kind = 'humidity')}
				>
					Humidity sensor
				</button>
				<button
					type="button"
					aria-pressed={kind === 'scale'}
					class={pill(kind === 'scale')}
					onclick={() => (kind = 'scale')}
				>
					Scale
				</button>
			</div>
			<p class="mt-1.5 text-xs text-slate-500 dark:text-slate-400">
				{kind === 'humidity'
					? 'The message is a number in percent, or JSON with humidity (and temperature), as Zigbee2MQTT, ESPHome and Tasmota send.'
					: 'The message is the weight in grams with the spool on it, or JSON with weight_g. The spool’s empty weight is taken off, as on the Scale page.'}
			</p>
		</fieldset>
		<label class="block">
			<span class={label}>Topic</span>
			<input
				class={input}
				required
				maxlength="500"
				bind:value={topic}
				placeholder={kind === 'humidity' ? 'zigbee2mqtt/drybox' : 'scale/spool1/weight'}
				autocapitalize="off"
				spellcheck="false"
			/>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				The exact topic, without # or +.
			</span>
		</label>
		{#if kind === 'humidity'}
			<fieldset>
				<legend class={label}>It sits</legend>
				<div class="mt-1 flex flex-wrap gap-1">
					<button
						type="button"
						aria-pressed={where === 'location'}
						class={pill(where === 'location')}
						onclick={() => (where = 'location')}
					>
						In a location
					</button>
					<button
						type="button"
						aria-pressed={where === 'spool'}
						class={pill(where === 'spool')}
						onclick={() => (where = 'spool')}
					>
						With one spool
					</button>
				</div>
			</fieldset>
		{/if}
		{#if kind === 'humidity' && where === 'location'}
			<label class="block">
				<span class={label}>Location</span>
				<select class={input} required bind:value={locationId}>
					<option value="" disabled>Pick a location</option>
					{#each mine as l (l.id)}
						<option value={l.id}>{l.name}</option>
					{/each}
				</select>
				<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
					Each reading goes to every spool kept there.
				</span>
			</label>
		{:else}
			<div>
				<span class={label}>Spool</span>
				<SpoolPicker
					class="mt-1"
					label="Spool the sensor is for"
					{spools}
					value={spoolId}
					none={kind === 'scale' ? 'The message names the spool' : null}
					onpick={(id) => (spoolId = id)}
				/>
				{#if kind === 'scale'}
					<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
						Without a spool here, the JSON says which with spool (its label code) or tag_uid.
					</span>
				{/if}
			</div>
		{/if}
		<div class="flex gap-2">
			<button
				type="submit"
				disabled={busy || (kind === 'humidity' && where === 'spool' && !spoolId)}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
			>
				Add
			</button>
			<button
				type="button"
				onclick={() => (open = false)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
			>
				Cancel
			</button>
		</div>
	</form>
{/if}

{#if loading}
	<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
{:else if !inputs.length && !open}
	<p class="text-sm text-slate-500 dark:text-slate-400">None yet.</p>
{:else}
	<ul class="divide-y divide-slate-200 dark:divide-slate-800">
		{#each inputs as i (i.id)}
			<li class="flex flex-wrap items-start justify-between gap-2 py-2.5">
				<div class="min-w-0">
					<p class="font-medium break-all">{i.topic}</p>
					<p class="text-xs text-slate-500 dark:text-slate-400">{about(i)}</p>
					<p class="text-xs text-slate-500 dark:text-slate-400">
						{#if i.last_seen_at}
							{dateTime(i.last_seen_at)}: {i.last_result ?? 'heard'}
						{:else}
							Nothing heard yet
						{/if}
					</p>
				</div>
				{#if confirmDelete === i.id}
					<ConfirmInline
						message="Stop listening to this topic?"
						confirm="Remove"
						{busy}
						onconfirm={() => remove(i)}
						oncancel={() => (confirmDelete = null)}
					/>
				{:else}
					<button
						type="button"
						class="{small} hover:text-red-600 dark:hover:text-red-400"
						onclick={() => (confirmDelete = i.id)}
					>
						Remove…
					</button>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
