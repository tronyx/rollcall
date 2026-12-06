<script lang="ts">
	// A background job as it runs: what it is doing, how far it is, and a
	// way to stop it. It follows the job itself (the `jobs` live update,
	// and asking now and then in case that is down) and says when it ended.
	import { api } from '#lib/api/client.ts';
	import type { Job } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { isRunning, jobLine, jobPercent } from '#lib/util/jobs.ts';
	import { onMount } from 'svelte';

	let {
		job = $bindable(),
		onend,
		cancellable = true,
		class: extra = ''
	}: {
		job: Job;
		/** Once, when the job is no longer running. */
		onend?: (job: Job) => void;
		/** Whether to offer stopping it. */
		cancellable?: boolean;
		class?: string;
	} = $props();

	let stopping = $state(false);
	let ended = false;
	const percent = $derived(jobPercent(job));

	async function refresh() {
		if (ended) return;
		try {
			const now = await api.job(job.id);
			if (ended) return;
			job = now;
			if (!isRunning(now)) {
				ended = true;
				onend?.(now);
			}
		} catch {
			// Asked again at the next change or tick.
		}
	}

	onMount(() => {
		const stop = onLiveChange(['jobs'], refresh, 100);
		const tick = setInterval(refresh, 2000);
		void refresh();
		return () => {
			stop();
			clearInterval(tick);
		};
	});

	async function cancel() {
		stopping = true;
		try {
			await api.cancelJob(job.id);
		} catch {
			stopping = false;
		}
	}
</script>

<div class="rounded-lg bg-slate-100 px-3 py-2 dark:bg-slate-800 {extra}">
	<div class="flex items-center justify-between gap-3 text-sm">
		<span class="min-w-0 break-words" role="status" aria-live="polite">{jobLine(job)}</span>
		{#if cancellable}
			<button
				type="button"
				class="tap-pad shrink-0 text-xs font-medium underline disabled:opacity-50"
				disabled={stopping}
				onclick={cancel}
			>
				{stopping ? 'Stopping…' : 'Cancel'}
			</button>
		{/if}
	</div>
	<div
		class="mt-2 h-1.5 overflow-hidden rounded-full bg-slate-300 dark:bg-slate-700"
		role="progressbar"
		aria-label="Progress"
		aria-valuemin="0"
		aria-valuemax="100"
		aria-valuenow={percent ?? undefined}
	>
		<div
			class="h-full rounded-full bg-orange-600 transition-[width] duration-300 {percent === null
				? 'animate-pulse'
				: ''}"
			style="width: {percent ?? 100}%"
		></div>
	</div>
</div>
