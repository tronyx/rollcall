<script lang="ts">
	// Says so when the server is slow to answer, instead of leaving buttons
	// greyed out with no word. Reads can be started again; a change can't
	// (it might be made twice), so it can only be given up on.
	import { retrySlow, slowRequests, stopWaiting } from '#lib/api/client.ts';

	const button =
		'rounded-lg bg-white px-3 py-1.5 text-sm font-semibold text-slate-900 ring-1 ring-slate-300 hover:bg-slate-100 dark:bg-slate-800 dark:text-slate-100 dark:ring-line-strong dark:hover:bg-slate-700';
</script>

{#if $slowRequests.reads + $slowRequests.writes > 0}
	<div
		class="fixed inset-x-0 top-0 z-[60] flex justify-center px-3 pt-[max(0.5rem,env(safe-area-inset-top))] print:hidden"
	>
		<div
			class="flex max-w-xl flex-wrap items-center gap-x-3 gap-y-2 rounded-xl bg-slate-900 px-4 py-2.5 text-sm text-white shadow-lg ring-1 ring-slate-700 dark:bg-slate-100 dark:text-slate-900 dark:ring-slate-300"
			role="status"
		>
			<span class="min-w-0 flex-1 basis-48">
				{#if $slowRequests.waitingFor}
					Still working…
					<span class="opacity-80">{$slowRequests.waitingFor}</span>
				{:else}
					Taking longer than usual…
					{#if $slowRequests.writes > 0}
						<span class="opacity-80">Still saving: Rollcall hasn't answered yet.</span>
					{:else}
						<span class="opacity-80">Rollcall hasn't answered yet.</span>
					{/if}
				{/if}
			</span>
			{#if $slowRequests.reads > 0}
				<button type="button" class={button} onclick={retrySlow}>Retry</button>
			{/if}
			<button type="button" class={button} onclick={stopWaiting}>Stop waiting</button>
		</div>
	</div>
{/if}
