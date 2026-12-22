<script lang="ts">
	// What a part loaded on first use shows when it couldn't be fetched, as
	// the `{:catch}` of its `{#await import(…)}`. The notice at the bottom
	// offers the reload; `onfail` lets a dialog close again, so its button
	// works once more; `inline` says so where the part would have been.
	import { onMount } from 'svelte';
	import { partFailed } from '#lib/state/install.svelte.ts';

	let { onfail, inline = false }: { onfail?: () => void; inline?: boolean } = $props();

	onMount(() => {
		partFailed();
		onfail?.();
	});
</script>

{#if inline}
	<p class="text-sm text-slate-600 dark:text-slate-300" role="alert">
		This section couldn't load. Rollcall has probably been updated since this page opened: reload to
		use the new version.
	</p>
{/if}
