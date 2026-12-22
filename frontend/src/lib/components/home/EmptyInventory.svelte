<script lang="ts">
	// What the dashboard shows in place of a list with nothing in it.
	import { canWrite } from '#lib/state/session.svelte.ts';

	let {
		narrowed,
		onadd,
		onimport
	}: {
		/** Filters are on, so "nothing" may only mean nothing matches. */
		narrowed: boolean;
		onadd: () => void;
		/** Opens the import of a file, such as an export from Spoolman. */
		onimport: () => void;
	} = $props();
</script>

<div
	class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-line-strong"
>
	{#if narrowed}
		<p class="font-medium">No spools match.</p>
		<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
			Try fewer filters, or Clear filters above.
		</p>
	{:else if !canWrite()}
		<p class="font-medium">Nothing is shared with you yet</p>
		<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
			Your account is view only. Ask the person whose spools you want to see to share their
			locations with you, under Settings › Locations.
		</p>
	{:else}
		<p class="font-medium">No spools yet</p>
		<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
			Add your first one: search the community catalog by brand and color, paste a product link, or
			type it in. Coming from Spoolman or another app? Import its export file.
		</p>
		<div class="mt-4 flex flex-wrap justify-center gap-2">
			<button type="button" onclick={onadd} class="btn-primary shadow-sm"> + Add spool </button>
			<button type="button" onclick={onimport} class="btn-outline"> Import a file </button>
		</div>
	{/if}
</div>
