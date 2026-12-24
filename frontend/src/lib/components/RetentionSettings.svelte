<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { RetentionSettings } from '#lib/api/types.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let saved = $state<RetentionSettings | null>(null);
	// '' keeps everything.
	let activity = $state<number | ''>('');
	let humidity = $state<number | ''>('');

	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	const asSaved = (v: number | '') => (v === '' ? null : v);
	const changed = $derived(
		!!saved &&
			(asSaved(activity) !== (saved.activity_keep_days ?? null) ||
				asSaved(humidity) !== (saved.humidity_full_days ?? null))
	);
	unsaved(() => changed, 'the data kept');

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	function show(s: RetentionSettings) {
		saved = s;
		activity = s.activity_keep_days ?? '';
		humidity = s.humidity_full_days ?? '';
	}

	onMount(async () => {
		try {
			show(await api.retentionSettings());
		} catch (e) {
			error = message(e, 'Could not load the data kept.');
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!saved) return;
		// A shorter limit deletes, and that can't be undone.
		const shorter = (now: number | '', was: number | null | undefined) =>
			now !== '' && (was == null || now < was);
		if (
			(shorter(activity, saved.activity_keep_days) ||
				shorter(humidity, saved.humidity_full_days)) &&
			!confirm(
				"Rollcall will delete what is older than the new limit within a day, and it can't be undone. Make a backup first if you may want it back. Save?"
			)
		)
			return;
		busy = true;
		error = null;
		notice = null;
		try {
			show(
				await api.saveRetentionSettings({
					activity_keep_days: asSaved(activity),
					humidity_full_days: asSaved(humidity)
				})
			);
			notice = 'Saved.';
		} catch (err) {
			error = message(err, 'Could not save.');
		} finally {
			busy = false;
		}
	}

	const choices: { days: number; label: string }[] = [
		{ days: 90, label: '3 months' },
		{ days: 180, label: '6 months' },
		{ days: 365, label: '12 months' },
		{ days: 730, label: '24 months' },
		{ days: 1825, label: '5 years' }
	];
	const label = (days: number) => choices.find((c) => c.days === days)?.label ?? `${days} days`;
	// A number of days saved through the API that isn't one of the choices.
	const other = (v: number | '') => (v !== '' && !choices.some((c) => c.days === v) ? v : null);
</script>

<h2 class="font-semibold">Data kept</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	How long Rollcall keeps the activity feed and humidity readings, for every account. Both keep
	everything until you pick a limit. A clean-up applies it once a day.
</p>

{#if saved}
	<form onsubmit={save} class="mt-3 space-y-4">
		<div class="grid gap-3 sm:grid-cols-2">
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-activity" class="field-label">Activity</label>
					<Help id="retention.activity" label="Activity" />
				</span>
				<select id="{uid}-activity" bind:value={activity} class="field mt-1 w-full">
					<option value="">Keep everything</option>
					{#each choices as c (c.days)}
						<option value={c.days}>{c.label}</option>
					{/each}
					{#if other(activity) !== null}
						<option value={other(activity)}>{other(activity)} days</option>
					{/if}
				</select>
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					{#if activity === ''}
						Every entry is kept.
					{:else}
						Entries older than {label(activity)} are deleted. Each spool keeps its newest entry.
					{/if}
				</p>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-humidity" class="field-label">Humidity readings in full</label>
					<Help id="retention.humidity" label="Humidity readings in full" />
				</span>
				<select id="{uid}-humidity" bind:value={humidity} class="field mt-1 w-full">
					<option value="">Keep everything</option>
					{#each choices as c (c.days)}
						<option value={c.days}>{c.label}</option>
					{/each}
					{#if other(humidity) !== null}
						<option value={other(humidity)}>{other(humidity)} days</option>
					{/if}
				</select>
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					{#if humidity === ''}
						Every reading is kept.
					{:else}
						Readings older than {label(humidity)} are thinned to the last one of each day, for each spool
						and each location.
					{/if}
				</p>
			</div>
		</div>

		<div class="flex flex-wrap gap-2">
			<button type="submit" disabled={busy || !changed} class="btn-primary px-3 py-1.5">
				Save
			</button>
		</div>
	</form>
{/if}
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
