<script lang="ts">
	// Settings › Shop for a login invited into someone's shop: whose shop it
	// works in, and leaving it to be back in its own.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ShopAccess } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { loadPrefs } from '#lib/state/prefs.svelte.ts';

	let { shop }: { shop: ShopAccess } = $props();

	let leaving = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function leave() {
		busy = true;
		error = null;
		try {
			await api.leaveShop();
			leaving = false;
			await loadPrefs();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not leave the shop.';
		} finally {
			busy = false;
		}
	}
</script>

<section class="card" aria-label="Your shop">
	<p class="text-sm text-slate-600 dark:text-slate-300">
		You work in {shop.owner_name}'s shop as {shop.role === 'staff' ? 'staff' : 'a viewer'}.
		{shop.owner_name} sets it up.
	</p>
	{#if leaving}
		<ConfirmInline
			message="Leave {shop.owner_name}'s shop? You're back in your own, and {shop.owner_name} has to invite you again for you to come back."
			confirm="Leave the shop"
			{busy}
			onconfirm={leave}
			oncancel={() => (leaving = false)}
		/>
	{:else}
		<button type="button" class="btn-outline mt-3" onclick={() => (leaving = true)}>
			Leave the shop
		</button>
	{/if}
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</section>
