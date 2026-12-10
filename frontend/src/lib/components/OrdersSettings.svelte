<script lang="ts">
	// Turns the Orders page on or off for this account.
	import { api, ApiError } from '#lib/api/client.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { resolve } from '$app/paths';
	import InvoiceSettings from '#lib/components/InvoiceSettings.svelte';
	import PaymentMethodsSettings from '#lib/components/PaymentMethodsSettings.svelte';

	let { currency = 'USD' }: { currency?: string } = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);

	async function toggle(e: Event) {
		const on = (e.currentTarget as HTMLInputElement).checked;
		busy = true;
		error = null;
		try {
			prefs.orders = (await api.setOrderSettings(on)).enabled;
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't change it.";
			prefs.orders = !on;
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="mb-2 font-semibold">Orders</h2>
<label class="inline-flex items-center gap-2 text-sm font-medium">
	<input
		type="checkbox"
		checked={prefs.orders}
		disabled={busy}
		onchange={toggle}
		class="size-4 rounded accent-orange-600"
	/>
	Track orders and customers
</label>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	For selling what you print: adds <strong>Orders</strong> to the menu, with customers, each order's
	items and status, invoices, and what the prints you link to an order cost.
	{#if prefs.orders}<a class="link-action" href={resolve('/orders')}>Open Orders</a>{/if}
</p>
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
{#if prefs.orders}
	<InvoiceSettings />
	<PaymentMethodsSettings {currency} />
{/if}
