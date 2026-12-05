<script lang="ts">
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { api } from '#lib/api/client.ts';
	import type { UpdateStatus } from '#lib/api/types.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	// Dismissing hides this newer build; the next one shows again.
	const KEY = 'rollcall.update-dismissed';
	let status = $state<UpdateStatus | null>(null);
	let dismissed = $state<string | null>(null);

	onMount(() => {
		try {
			dismissed = localStorage.getItem(KEY);
		} catch {
			// Private windows may refuse; it just shows again next visit.
		}
		api
			.updateStatus()
			.then((s) => (status = s))
			.catch(() => {});
	});

	function dismiss() {
		if (!status?.newer) return;
		dismissed = status.newer.commit;
		try {
			localStorage.setItem(KEY, dismissed);
		} catch {
			// See above.
		}
	}

	const newer = $derived(status?.newer && status.newer.commit !== dismissed ? status.newer : null);
	const preview = $derived(status?.channel === 'develop');
</script>

{#if newer}
	<div
		class="mb-4 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg px-3 py-2 text-sm {NOTICE_TINT} print:hidden"
		role="status"
	>
		<NoticeIcon kind="info" />
		<p class="min-w-0 flex-1">
			<span class="font-semibold">A newer Rollcall {preview ? 'preview' : 'release'} is out</span>
			with {newer.changes}
			{newer.changes === 1 ? 'change' : 'changes'}{newer.published_at
				? ` (${dayOf(newer.published_at)})`
				: ''}. Pull the new image or download, then restart.
		</p>
		<a
			href={newer.url}
			target="_blank"
			rel="noopener noreferrer"
			class="font-semibold underline-offset-2 hover:underline"
		>
			What's new
		</a>
		<button
			type="button"
			onclick={dismiss}
			class="text-sky-800/80 hover:text-sky-950 dark:text-sky-200/80 dark:hover:text-white"
		>
			Dismiss
		</button>
	</div>
{/if}
