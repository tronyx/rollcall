<script lang="ts">
	import { resolve } from '$app/paths';

	let {
		title = "This page isn't here",
		children
	}: { title?: string; children?: import('svelte').Snippet } = $props();
</script>

<!-- A link that leads nowhere: say so plainly, with the way back. -->
<div
	class="mx-auto mt-8 max-w-md rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-slate-700"
>
	<h1 class="text-lg font-semibold">{title}</h1>
	<p class="mx-auto mt-1 max-w-sm text-sm text-slate-600 dark:text-slate-300">
		{#if children}{@render children()}{:else}
			The link may be old or mistyped.
		{/if}
	</p>
	<a
		href={resolve('/')}
		class="mt-4 inline-block rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800"
	>
		Back to your spools
	</a>
</div>
