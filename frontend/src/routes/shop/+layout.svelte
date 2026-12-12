<script lang="ts">
	import type { Snippet } from 'svelte';
	import { page } from '$app/state';
	import ShopMenu from '#lib/components/shop/ShopMenu.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';

	// Orders, customers, the sales report and the price calculator, with the
	// Shop's menu beside them. With orders turned off, the price calculator
	// still works on its own, without the menu. The page is drawn in one place
	// whichever it is, so it isn't loaded again (or its edits lost) when the
	// setting arrives or changes; its column is kept until the setting is known.
	let { children }: { children: Snippet } = $props();
	const menu = $derived(prefs.orders || !prefs.ordersKnown);
</script>

<div class={menu ? 'md:grid md:grid-cols-[13rem_minmax(0,1fr)] md:gap-6' : ''}>
	{#if prefs.orders}
		<ShopMenu route={page.route.id ?? ''} />
	{:else if menu}
		<div class="hidden md:block" aria-hidden="true"></div>
	{/if}
	<div class="min-w-0">{@render children()}</div>
</div>
