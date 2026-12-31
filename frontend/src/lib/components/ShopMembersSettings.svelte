<script lang="ts">
	// Who the shop is shared with: staff work its orders, customers and
	// payments, viewers only look. Someone is in the shop only once they
	// accept its invite, and works in one shop at a time.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewShopMember, ShopInvite, ShopMember } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { onMount } from 'svelte';

	let members = $state<ShopMember[] | null>(null);
	let invites = $state<ShopInvite[]>([]);
	let username = $state('');
	let role = $state<NewShopMember['role']>('staff');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let removing = $state<string | null>(null);

	onMount(async () => {
		try {
			[members, invites] = await Promise.all([api.shopMembers(), api.shopInvites()]);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load who the shop is shared with.';
		}
	});

	async function invite(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const i = await api.inviteToShop({ username: username.trim(), role });
			invites = [...invites.filter((x) => x.user_id !== i.user_id), i];
			username = '';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not send the invite.';
		} finally {
			busy = false;
		}
	}

	async function cancel(i: ShopInvite) {
		busy = true;
		error = null;
		try {
			await api.cancelShopInvite(i.user_id);
			invites = invites.filter((x) => x.user_id !== i.user_id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not take the invite back.';
		} finally {
			busy = false;
		}
	}

	async function remove(m: ShopMember) {
		busy = true;
		error = null;
		try {
			await api.removeShopMember(m.user_id);
			members = (members ?? []).filter((x) => x.user_id !== m.user_id);
			removing = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not take them out of the shop.';
		} finally {
			busy = false;
		}
	}

	const roleName = (r: string) => (r === 'staff' ? 'Staff' : 'Viewer');
	const day = (at: string) => new Date(at).toLocaleDateString();
	const hint = 'text-sm text-slate-600 dark:text-slate-300';
</script>

<section aria-label="People">
	<h2 class="font-semibold">People</h2>
	<p class="{hint} mt-1">
		Share the shop with other logins on this Rollcall. Staff work its orders, customers and
		payments; viewers only look. Only you change its settings. Someone joins once they accept your
		invite, works in one shop at a time, and has their own back when they leave.
	</p>
	{#if members?.length}
		<ul class="mt-3 space-y-2 text-sm">
			{#each members as m (m.user_id)}
				<li>
					<div class="flex items-center justify-between gap-2">
						<span>
							<span class="font-medium">{m.username}</span>
							<span class="text-xs text-slate-500 dark:text-slate-400">{roleName(m.role)}</span>
						</span>
						{#if removing !== m.user_id}
							<button
								type="button"
								class="text-xs font-medium text-red-700 hover:underline dark:text-red-400"
								onclick={() => (removing = m.user_id)}
							>
								Remove
							</button>
						{/if}
					</div>
					{#if removing === m.user_id}
						<ConfirmInline
							message="Take {m.username} out of the shop? They're back in their own."
							confirm="Remove {m.username}"
							{busy}
							onconfirm={() => remove(m)}
							oncancel={() => (removing = null)}
						/>
					{/if}
				</li>
			{/each}
		</ul>
	{:else if members}
		<p class="{hint} mt-3">Only you work in this shop.</p>
	{/if}
	{#if invites.length}
		<h3 class="mt-4 text-sm font-medium" id="shop-invited">Invited</h3>
		<ul class="mt-2 space-y-2 text-sm" aria-labelledby="shop-invited">
			{#each invites as i (i.user_id)}
				<li class="flex items-center justify-between gap-2">
					<span>
						<span class="font-medium">{i.username}</span>
						<span class="text-xs text-slate-500 dark:text-slate-400">
							{roleName(i.role)} · waits for an answer until {day(i.expires_at)}
						</span>
					</span>
					<button
						type="button"
						class="text-xs font-medium text-red-700 hover:underline dark:text-red-400"
						disabled={busy}
						onclick={() => cancel(i)}
						aria-label="Cancel the invite to {i.username}"
					>
						Cancel
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	<form onsubmit={invite} class="mt-3 flex flex-wrap items-end gap-2">
		<label class="block">
			<span class="field-label">Username</span>
			<input bind:value={username} required class="field mt-1" />
		</label>
		<label class="block">
			<span class="field-label">Role</span>
			<select bind:value={role} class="field mt-1">
				<option value="staff">Staff</option>
				<option value="viewer">Viewer</option>
			</select>
		</label>
		<button type="submit" class="btn-primary" disabled={busy || !username.trim()}>Invite</button>
	</form>
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</section>
