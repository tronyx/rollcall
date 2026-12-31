<script lang="ts">
	import { resolve } from '$app/paths';

	let {
		title = "This page isn't here",
		href = resolve('/'),
		back = 'Back to your spools',
		children
	}: {
		title?: string;
		/** Where the button goes, and what it says. */
		href?: string;
		back?: string;
		children?: import('svelte').Snippet;
	} = $props();
</script>

<!-- A link that leads nowhere: say so plainly, with the way back. -->
<div
	class="mx-auto mt-8 max-w-md rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-line-strong"
>
	<h1 class="text-lg font-semibold">{title}</h1>
	<p class="mx-auto mt-1 max-w-sm text-sm text-slate-600 dark:text-slate-300">
		{#if children}{@render children()}{:else}
			The link may be old or mistyped.
		{/if}
	</p>
	<a {href} class="btn-primary mt-4 inline-block shadow-sm">{back}</a>
</div>
