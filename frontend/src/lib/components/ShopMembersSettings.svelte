<script lang="ts">
	// Who the shop is shared with: staff work its orders, customers and
	// payments, viewers only look. Someone works in one shop at a time.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewShopMember, ShopMember } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { onMount } from 'svelte';

	let members = $state<ShopMember[] | null>(null);
	let username = $state('');
	let role = $state<NewShopMember['role']>('staff');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let removing = $state<string | null>(null);

	onMount(async () => {
		try {
			members = await api.shopMembers();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load who the shop is shared with.';
		}
	});

	async function add(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const m = await api.addShopMember({ username: username.trim(), role });
			members = [...(members ?? []), m];
			username = '';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not share the shop.';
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

	const hint = 'text-sm text-slate-600 dark:text-slate-300';
</script>

<section aria-label="People">
	<h2 class="font-semibold">People</h2>
	<p class="{hint} mt-1">
		Share the shop with other logins on this Rollcall. Staff work its orders, customers and
		payments; viewers only look. Only you change its settings. Someone works in one shop at a time,
		and their own comes back when you take them out.
	</p>
	{#if members?.length}
		<ul class="mt-3 space-y-2 text-sm">
			{#each members as m (m.user_id)}
				<li>
					<div class="flex items-center justify-between gap-2">
						<span>
							<span class="font-medium">{m.username}</span>
							<span class="text-xs text-slate-500 dark:text-slate-400">
								{m.role === 'staff' ? 'Staff' : 'Viewer'}
							</span>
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
	<form onsubmit={add} class="mt-3 flex flex-wrap items-end gap-2">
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
		<button type="submit" class="btn-primary" disabled={busy || !username.trim()}>Add</button>
	</form>
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</section>
