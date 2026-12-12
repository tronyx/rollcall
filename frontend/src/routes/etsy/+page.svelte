<script lang="ts">
	// Where Etsy sends you back after you sign in to your shop: the code it
	// sends goes to Rollcall, then on to Settings › Orders.
	import { api, ApiError } from '#lib/api/client.ts';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';

	let error = $state<string | null>(null);

	onMount(async () => {
		const q = new URLSearchParams(location.search);
		const code = q.get('code');
		const state = q.get('state');
		if (q.get('error')) {
			error =
				q.get('error') === 'access_denied'
					? "Etsy says you said no, so Rollcall isn't connected to your shop."
					: `Etsy said: ${q.get('error_description') || q.get('error')}`;
			return;
		}
		if (!code || !state) {
			error = "Etsy didn't send a sign-in back. Connect again from Settings › Orders.";
			return;
		}
		try {
			await api.etsyCallback(code, state);
			await goto(`${resolve('/settings')}#orders`, { replaceState: true });
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't finish connecting to Etsy.";
		}
	});
</script>

<svelte:head><title>Etsy · Rollcall</title></svelte:head>

<section class="card mx-auto max-w-lg">
	<div class="mb-2"><PageTitle eyebrow="Shop" title="Etsy" /></div>
	{#if error}
		<p class="text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>
		<p class="mt-3">
			<a class="link-action" href={`${resolve('/settings')}#orders`}>Back to Settings › Orders</a>
		</p>
	{:else}
		<p class="text-sm text-slate-600 dark:text-slate-300" role="status">Connecting your shop…</p>
	{/if}
</section>
