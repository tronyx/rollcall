<script lang="ts">
	// The customer of an order, picked by typing: recent customers first,
	// two of the same name told apart, and a new one added from what was
	// typed.
	import type { Customer } from '#lib/api/types.ts';
	import Combobox from '#lib/components/Combobox.svelte';
	import { contactOf, customerMatches, customerName } from '#lib/util/customers.ts';
	import { shipsTo } from '#lib/util/addresses.ts';

	let {
		customers,
		value,
		onpick,
		onnew = null,
		disabled = false,
		class: cls = ''
	}: {
		customers: Customer[];
		value: string | null | undefined;
		onpick: (id: string | null) => void;
		/** Adds someone new, named as typed; left out where that can't be done. */
		onnew?: ((name: string) => void) | null;
		disabled?: boolean;
		class?: string;
	} = $props();

	// Archived customers are left out, unless the order already has one.
	const choices = $derived(customers.filter((c) => !c.archived_at || c.id === value));
	const current = $derived(choices.find((c) => c.id === value));

	/** Most recent order first with nothing typed; else those that match. */
	function search(list: Customer[], q: string) {
		if (q.trim()) return list.filter((c) => customerMatches(c, q));
		return [...list].sort((a, b) =>
			(b.last_ordered_on ?? '').localeCompare(a.last_ordered_on ?? '')
		);
	}

	function place(c: Customer) {
		const a = shipsTo(c);
		return a ? [a.city, a.region].filter(Boolean).join(', ') : '';
	}
	// What tells them from others: their email, phone or town, then orders.
	function about(c: Customer) {
		const orders =
			c.order_count === 0
				? 'no orders'
				: c.order_count === 1
					? '1 order'
					: `${c.order_count} orders`;
		return [contactOf(c), c.email || c.phone || place(c) || 'no email', orders]
			.filter(Boolean)
			.join(' · ');
	}
</script>

<Combobox
	items={choices}
	id={(c) => c.id}
	{search}
	{value}
	{onpick}
	label="Customer"
	shown={current ? customerName(current) : 'No customer'}
	searching="Type a name, email or phone…"
	none="No customer"
	nothing={(q) => `No customer matches "${q}".`}
	create={onnew ? { label: (q) => `+ Add "${q}" as a new customer`, run: onnew } : null}
	{disabled}
	class={cls}
>
	{#snippet option(c: Customer)}
		<span class="min-w-0 flex-1">
			<span class="block truncate">{customerName(c)}</span>
			<span class="block truncate text-xs text-slate-600 dark:text-slate-400">{about(c)}</span>
		</span>
	{/snippet}
</Combobox>
