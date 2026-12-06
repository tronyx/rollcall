<script lang="ts">
	// How the scan of the library folder is going, and what it found.
	import JobProgress from '#lib/components/JobProgress.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import type { Job, LibraryScan } from '#lib/api/types.ts';
	import { libraryScan } from '#lib/state/libraryScan.svelte.ts';
	import { isRunning, jobProblem, scanSummary } from '#lib/util/jobs.ts';

	let {
		onchanged,
		class: extra = ''
	}: {
		/** After a scan ended, however it went: it may have added models. */
		onchanged?: () => void;
		class?: string;
	} = $props();

	const job = $derived(libraryScan.job);
	const problem = $derived(job ? jobProblem(job) : null);
</script>

{#if libraryScan.error}
	<Notice kind="error" class="mb-4">{libraryScan.error}</Notice>
{/if}
{#if job && isRunning(job)}
	{#key job.id}
		<JobProgress
			bind:job={() => job, (now) => (libraryScan.job = now as Job<LibraryScan>)}
			onend={() => onchanged?.()}
			class="mb-4"
		/>
	{/key}
{:else if job && problem}
	<Notice kind={job.state === 'cancelled' ? 'info' : 'error'} class="mb-4">
		{job.state === 'cancelled'
			? 'The scan was cancelled. What it had already added stays.'
			: `The scan didn't finish: ${problem}`}
		<button type="button" class="ml-1 text-xs underline" onclick={() => (libraryScan.job = null)}>
			Hide
		</button>
	</Notice>
{:else if job?.result}
	<section class="{extra} text-sm" aria-label="Scan result">
		<p>{scanSummary(job.result)}</p>
		{#if job.result.problems.length}
			<details class="mt-2">
				<summary class="cursor-pointer">
					{job.result.problems.length}
					{job.result.problems.length === 1 ? "file couldn't" : "files couldn't"} be read
				</summary>
				<ul class="mt-1 list-disc pl-5 text-slate-600 dark:text-slate-400">
					{#each job.result.problems as p (p)}<li class="break-words">{p}</li>{/each}
				</ul>
			</details>
		{/if}
		<button type="button" class="mt-2 text-xs underline" onclick={() => (libraryScan.job = null)}>
			Hide
		</button>
	</section>
{/if}
