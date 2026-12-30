<script lang="ts">
	// What an hour of the seller's own time counts for on an order.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import { typedNumber } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let { currency = 'USD' }: { currency?: string } = $props();

	let rate = $state<number | string | null>('');
	let opened = $state<number | string | null>('');
	let loaded = $state(false);
	let busy = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);

	unsaved(() => loaded && changed(rate, opened), 'your hourly rate');

	function show(v: number | null) {
		rate = v ?? '';
		opened = rate;
	}

	onMount(async () => {
		try {
			show((await api.shopCosts()).labor_per_hour ?? null);
			loaded = true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load your hourly rate.';
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		saved = false;
		error = null;
		try {
			show((await api.setShopCosts({ labor_per_hour: typedNumber(rate) })).labor_per_hour ?? null);
			saved = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save your hourly rate.';
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="mb-1 font-semibold">Your time</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	What an hour of your work counts for when you fill in how long an order took. It comes off the
	order's profit. Leave it empty to leave your time out. Orders already filled in keep their rate.
</p>
<form onsubmit={save} class="flex flex-wrap items-end gap-3">
	<label class="block w-48">
		<span class="field-label">Per hour ({currency})</span>
		<input
			type="number"
			min="0"
			step="0.01"
			bind:value={rate}
			disabled={!loaded}
			oninput={() => (saved = false)}
			class="field mt-1 w-full"
		/>
	</label>
	<button type="submit" class="btn-primary" disabled={busy || !loaded}>Save</button>
	{#if saved}
		<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">Saved.</span>
	{/if}
</form>
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
