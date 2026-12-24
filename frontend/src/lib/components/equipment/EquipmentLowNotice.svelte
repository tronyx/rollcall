<script lang="ts">
	// Above the equipment list: how many items are running low, and a toggle
	// to show only those.
	import Notice from '#lib/components/Notice.svelte';

	let {
		count,
		low = $bindable(false)
	}: {
		/** How many of the items the tab and filters show are running low. */
		count: number;
		/** Show only the items running low. */
		low?: boolean;
	} = $props();

	const items = $derived(count === 1 ? '1 item' : `${count} items`);
</script>

{#if count > 0 || low}
	<Notice kind="warning" class="mb-4" pressed={low} onclick={() => (low = !low)}>
		{#if count === 0}
			Nothing here is running low. <span class="link-action">Show all</span>
		{:else if low}
			Showing the {items} running low. <span class="link-action">Show all</span>
		{:else}
			{items} running low. <span class="link-action">Show only these</span>
		{/if}
	</Notice>
{/if}
