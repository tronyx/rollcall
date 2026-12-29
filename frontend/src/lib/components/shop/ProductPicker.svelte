<script lang="ts">
	// The product an order's item is sold from, found by typing its name,
	// option, SKU or filament.
	import Combobox from '#lib/components/Combobox.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { money } from '#lib/util/format.ts';
	import { itemName, productMatches, type ProductChoice } from '#lib/util/products.ts';

	let {
		choices,
		value,
		onpick,
		disabled = false,
		class: cls = ''
	}: {
		choices: ProductChoice[];
		value: string | null | undefined;
		onpick: (id: string | null) => void;
		disabled?: boolean;
		class?: string;
	} = $props();

	const current = $derived(choices.find((c) => c.id === value));
	const search = (list: ProductChoice[], q: string) =>
		list.filter((c) => productMatches({ ...c.product, options: [c.option] }, q.trim()));
</script>

<Combobox
	items={choices}
	id={(c) => c.id}
	{search}
	{value}
	{onpick}
	label="Product"
	shown={current ? itemName(current) : 'Not from a product'}
	searching="Type a name, color or SKU…"
	none="Not from a product"
	nothing={(q) => `No product matches "${q}".`}
	{disabled}
	class={cls}
>
	{#snippet option(c: ProductChoice)}
		{#if c.option.color_hex}<ColorSwatch hex={c.option.color_hex} size="xs" />{/if}
		<span class="min-w-0 flex-1">
			<span class="block truncate">{itemName(c)}</span>
			<span class="block truncate text-xs text-slate-600 dark:text-slate-400">
				{[money(c.option.price, c.product.currency), c.option.sku, c.option.filament_name]
					.filter(Boolean)
					.join(' · ')}
			</span>
		</span>
	{/snippet}
</Combobox>
