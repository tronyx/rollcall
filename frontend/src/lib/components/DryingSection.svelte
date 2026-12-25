<script lang="ts">
	// A spool's time in the dryer: the run it's in now, with how long is left,
	// and the ones before it.
	import { untrack } from 'svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { DryingSession, Spool } from '#lib/api/types.ts';
	import { dryingPlan, dryingRan, minutesWords } from '#lib/util/care.ts';
	import { endedText, timeLeft } from '#lib/util/dryers.ts';
	import { serverNow, useServerClock } from '#lib/state/serverClock.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import ConfirmInline from './ConfirmInline.svelte';
	import DryingDialog from './DryingDialog.svelte';

	let {
		spool,
		card,
		readonly = false,
		onchanged
	}: {
		spool: Spool;
		card: string;
		readonly?: boolean;
		/** After drying started or ended, with the spool it is about. */
		onchanged: (spoolId: string) => void;
	} = $props();

	let sessions = $state<DryingSession[]>([]);
	let loaded = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let dialog = $state(false);
	let confirmId = $state<string | null>(null);
	let showAll = $state(false);
	// The server's clock, so a device whose own clock is off still counts right.
	let now = $state(serverNow());

	async function load(id: string) {
		try {
			sessions = (await api.spoolDrying(id)).sessions;
			loaded = true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't load the drying history.";
		}
	}

	// Read again when the spool goes in or comes out, here or elsewhere, and
	// not for every other change to it.
	const stamp = $derived(`${spool.id}|${spool.status}|${spool.last_dried_at}`);
	$effect(() => {
		void stamp;
		load(untrack(() => spool.id));
	});

	const running = $derived(sessions.find((s) => !s.ended_at) ?? null);
	const past = $derived(sessions.filter((s) => s.ended_at));
	const shown = $derived(showAll ? past : past.slice(0, 5));
	const canStart = $derived(
		!readonly && !running && spool.status !== 'empty' && spool.status !== 'archived'
	);

	// The time left counts down while a run is on.
	// By the run's id: reading the same run again isn't a new one.
	const runningId = $derived(running?.id ?? null);
	$effect(() => {
		if (!runningId) return;
		now = serverNow();
		const t = setInterval(() => (now = serverNow()), 1000);
		const stopClock = useServerClock(() => (now = serverNow()));
		return () => {
			clearInterval(t);
			stopClock();
		};
	});

	async function end(s: DryingSession) {
		busy = true;
		error = null;
		try {
			await api.endDrying(s.id);
			await load(spool.id);
			onchanged(spool.id);
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't end it.";
		} finally {
			busy = false;
		}
	}

	async function remove(s: DryingSession) {
		confirmId = null;
		try {
			await api.deleteDrying(s.id);
			sessions = sessions.filter((x) => x.id !== s.id);
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't delete it.";
		}
	}

	function started(made: DryingSession[]) {
		// One spool of a sealed entry of several goes in on its own entry.
		const mine = made[0]?.spool_id ?? spool.id;
		if (mine === spool.id) load(spool.id);
		onchanged(mine);
	}

	/** "Sunlu S4, slot 2", or just the dryer's name; null when no dryer was said. */
	function place(s: DryingSession): string | null {
		if (!s.dryer_name) return null;
		return s.slot != null ? `${s.dryer_name}, slot ${s.slot}` : s.dryer_name;
	}

	/** "Ran 4 h at 55°C in Sunlu S4, slot 2", for a finished run. */
	function pastLine(s: DryingSession): string {
		const ran = dryingRan(s);
		const parts = [ran != null ? `Ran ${minutesWords(ran)}` : 'Ran'];
		if (s.temperature_c != null) parts.push(`at ${s.temperature_c}°C`);
		if (place(s)) parts.push(`in ${place(s)}`);
		return parts.join(' ');
	}

	/** How a finished run ended, in a few words. */
	function howEnded(s: DryingSession): string {
		if (s.ended_by === 'timer') return 'the time ran out';
		return endedText(s) ?? 'ended by hand';
	}

	const quiet = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<section class={card}>
	<div class="mb-2 flex items-center justify-between gap-2">
		<h2 class="font-semibold">Drying</h2>
		{#if loaded && canStart}
			<button type="button" data-write class="link-action" onclick={() => (dialog = true)}>
				Dry it…
			</button>
		{/if}
	</div>

	{#if error}<p class="mb-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

	{#if running}
		<div
			class="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl bg-accent-50 px-3 py-2 text-sm dark:bg-accent-950/60"
		>
			<span class="min-w-0 flex-1">
				<span class="font-medium">
					In {place(running) ?? 'the dryer'} · {timeLeft(running.ends_at, now)}
				</span>
				<span class="block {quiet}">
					Since {dateTime(running.started_at)}{dryingPlan(running)
						? ` · ${dryingPlan(running)}`
						: ''}{running.note ? ` · ${running.note}` : ''}
				</span>
			</span>
			{#if !readonly}
				<button
					type="button"
					data-write
					disabled={busy}
					class="btn-primary shrink-0 px-3 py-1.5"
					onclick={() => end(running)}
				>
					{busy ? 'Ending…' : 'End now'}
				</button>
			{/if}
		</div>
	{:else if loaded && !past.length}
		<p class="text-sm text-slate-600 dark:text-slate-400">
			{readonly
				? 'No drying runs.'
				: 'Start a run when the spool goes in the dryer. It goes back to active when the time is up, and "last dried" is kept for you.'}
		</p>
	{/if}

	{#if past.length}
		<ul class="divide-y divide-slate-100 text-sm dark:divide-line-soft {running ? 'mt-3' : ''}">
			{#each shown as s (s.id)}
				<li class="flex items-center justify-between gap-2 py-1.5">
					<span class="min-w-0">
						<span class="font-medium">{pastLine(s)}</span>
						<span class="block truncate {quiet}">
							{dateTime(s.started_at)} · {howEnded(s)}{s.note ? ` · ${s.note}` : ''}
						</span>
					</span>
					{#if !readonly && confirmId === s.id}
						<ConfirmInline onconfirm={() => remove(s)} oncancel={() => (confirmId = null)} />
					{:else if !readonly}
						<button
							type="button"
							data-write
							class="shrink-0 rounded px-2 py-1 text-xs font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
							onclick={() => (confirmId = s.id)}
							aria-label="Delete the drying run of {dateTime(s.started_at)}"
						>
							Delete
						</button>
					{/if}
				</li>
			{/each}
		</ul>
		{#if past.length > 5}
			<button type="button" class="mt-1 link-action" onclick={() => (showAll = !showAll)}>
				{showAll ? 'Show fewer' : `Show all ${past.length}`}
			</button>
		{/if}
	{/if}
</section>

<DryingDialog
	bind:open={dialog}
	spools={[{ id: spool.id, name: spoolLabel(spool) }]}
	onstarted={started}
/>
