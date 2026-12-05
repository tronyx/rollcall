<script lang="ts">
	// Says so when the server now runs a newer Rollcall than this page, and
	// offers to reload into it. Never reloads by itself: a form may be half
	// filled in.
	import { updated } from '$app/state';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { install, reloadForUpdate, refreshWorker } from '#lib/state/install.svelte.ts';

	const ready = $derived(install.updateReady || updated.current);

	// Have the new version's files fetched before Reload is pressed.
	$effect(() => {
		if (updated.current) refreshWorker();
	});
</script>

{#if ready}
	<div
		class="mb-4 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg px-3 py-2 text-sm {NOTICE_TINT} print:hidden"
		role="status"
	>
		<NoticeIcon kind="info" />
		<p class="min-w-0 flex-1 basis-48">
			<span class="font-semibold">Rollcall has been updated.</span>
			Reload to use the new version.
		</p>
		<button
			type="button"
			onclick={reloadForUpdate}
			class="rounded-lg bg-orange-700 px-3 py-1.5 font-semibold text-white hover:bg-orange-800"
		>
			Reload
		</button>
	</div>
{/if}
