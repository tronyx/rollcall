<script lang="ts">
	import { timeText, type Status } from '../api.ts';

	let { status }: { status: Status } = $props();

	const REMOVED = 'This Rollcall Connector was removed from Rollcall. Pair it again.';
	const dot = $derived(
		status.state === 'connected'
			? 'bg-emerald-500'
			: status.state === 'connecting' || status.state === 'unpaired'
				? 'bg-slate-400'
				: status.state === 'waiting'
					? 'bg-amber-500'
					: 'bg-red-500'
	);
</script>

<div class="flex items-start gap-3" role="status">
	<span class="mt-1.5 size-2.5 shrink-0 rounded-full {dot}" aria-hidden="true"></span>
	<div class="space-y-1 text-sm">
		{#if status.state === 'connected'}
			<p class="font-medium">Connected to Rollcall since {timeText(status.since)}.</p>
		{:else if status.state === 'connecting'}
			<p class="font-medium">Connecting to Rollcall.</p>
		{:else if status.state === 'unpaired'}
			<p class="font-medium">Not paired with Rollcall yet.</p>
		{:else if status.state === 'waiting'}
			<p class="font-medium">Not connected to Rollcall.</p>
			<p>{status.reason}</p>
			<p class="text-slate-600 dark:text-slate-400">It tries again at {timeText(status.until)}.</p>
		{:else if status.state === 'removed'}
			<p class="font-medium">{REMOVED}</p>
		{:else}
			<p class="font-medium">This Rollcall Connector needs an update. Pull the new image.</p>
		{/if}
	</div>
</div>
