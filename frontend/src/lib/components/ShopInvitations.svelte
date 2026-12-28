<script lang="ts">
	// The invites into other shops sent to this login. Nothing changes until
	// it accepts one: then it works in that shop instead of its own.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ShopInvitation } from '#lib/api/types.ts';
	import { loadPrefs } from '#lib/state/prefs.svelte.ts';
	import { onMount } from 'svelte';

	let invitations = $state<ShopInvitation[]>([]);
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			invitations = await api.shopInvitations();
		} catch {
			// No invites to show.
		}
	});

	async function answer(i: ShopInvitation, yes: boolean) {
		busy = true;
		error = null;
		try {
			if (yes) await api.acceptShopInvite(i.owner_id);
			else await api.declineShopInvite(i.owner_id);
			invitations = invitations.filter((x) => x.owner_id !== i.owner_id);
			// The shop this login works in may have changed.
			if (yes) await loadPrefs();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not answer the invite.';
		} finally {
			busy = false;
		}
	}

	const day = (at: string) => new Date(at).toLocaleDateString();
</script>

{#if invitations.length}
	<section class="card mb-4" aria-label="Invites">
		<h2 class="font-semibold">Invites</h2>
		<ul class="mt-2 space-y-3 text-sm">
			{#each invitations as i (i.owner_id)}
				<li>
					<p>
						<span class="font-medium">{i.owner_name}</span> invites you into their shop as
						{i.role === 'staff' ? 'staff' : 'a viewer'}. You'd work in it instead of your own until
						you leave; your own orders and customers stay as they are.
						<span class="text-xs text-slate-500 dark:text-slate-400">
							Until {day(i.expires_at)}.
						</span>
					</p>
					<div class="mt-2 flex gap-2">
						<button
							type="button"
							class="btn-primary"
							disabled={busy}
							onclick={() => answer(i, true)}
							aria-label="Accept {i.owner_name}'s invite"
						>
							Accept
						</button>
						<button
							type="button"
							class="btn-outline"
							disabled={busy}
							onclick={() => answer(i, false)}
							aria-label="Decline {i.owner_name}'s invite"
						>
							Decline
						</button>
					</div>
				</li>
			{/each}
		</ul>
		{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	</section>
{/if}
