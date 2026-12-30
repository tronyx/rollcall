<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Role, User } from '#lib/api/types.ts';
	import { ROLES } from '#lib/util/auth.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { hosting } from '#lib/state/hosting.svelte.ts';
	import { HOSTED_LOCAL_OFF } from '#lib/util/hosted.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let users = $state<User[]>([]);
	let registration = $state(false);
	let localNetwork = $state(true);
	let customerLinks = $state(false);
	// The megabytes each account may upload: empty for no limit.
	let quota = $state<number | string | null>(null);
	let savedQuota = $state<number | null>(null);
	let loaded = $state(false);

	let adding = $state(false);
	let newName = $state('');
	let newPassword = $state('');
	let newRole = $state<Role>('member');

	// The account whose password is being reset, or being confirmed for removal.
	let resetId = $state<string | null>(null);
	let resetPassword = $state('');
	let removeId = $state<string | null>(null);
	let notice = $state<string | null>(null);

	unsaved(() => loaded && changed(quotaValue, savedQuota), 'the storage limit');
	unsaved(() => adding && !!(newName.trim() || newPassword), 'the new account');
	unsaved(() => resetId !== null && !!resetPassword, 'the new password');

	let busy = $state(false);
	let error = $state<string | null>(null);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);
	const byName = (list: User[]) =>
		[...list].sort((a, b) => a.username.toLowerCase().localeCompare(b.username.toLowerCase()));

	onMount(async () => {
		try {
			const [u, s] = await Promise.all([api.users(), api.adminSettings()]);
			users = u;
			registration = s.registration_enabled;
			localNetwork = s.local_network_for_all;
			customerLinks = s.customer_links;
			quota = savedQuota = s.storage_quota_mb;
			loaded = true;
		} catch (e) {
			error = message(e, 'Could not load the accounts.');
		}
	});

	async function run(action: () => Promise<void>, fallback: string) {
		busy = true;
		error = null;
		notice = null;
		try {
			await action();
		} catch (e) {
			error = message(e, fallback);
		} finally {
			busy = false;
		}
	}

	const toggleRegistration = () =>
		run(async () => {
			registration = (await api.updateAdminSettings({ registration_enabled: !registration }))
				.registration_enabled;
		}, 'Could not change registration.');

	const toggleLocalNetwork = () =>
		run(async () => {
			localNetwork = (await api.updateAdminSettings({ local_network_for_all: !localNetwork }))
				.local_network_for_all;
		}, 'Could not change the setting.');

	const toggleCustomerLinks = () =>
		run(async () => {
			customerLinks = (await api.updateAdminSettings({ customer_links: !customerLinks }))
				.customer_links;
		}, 'Could not change the setting.');

	/** What the field holds, as megabytes or null for no limit. */
	const quotaValue = $derived(quota == null || quota === '' ? null : Number(quota));

	const saveQuota = (e: SubmitEvent) => {
		e.preventDefault();
		return run(async () => {
			const s = await api.updateAdminSettings({ storage_quota_mb: quotaValue });
			quota = savedQuota = s.storage_quota_mb;
			notice =
				savedQuota == null
					? 'Accounts can upload without a limit.'
					: `Each account can upload up to ${savedQuota} MB of photos and model files.`;
		}, 'Could not change the storage limit.');
	};

	const addUser = (e: SubmitEvent) => {
		e.preventDefault();
		return run(async () => {
			const user = await api.addUser({
				username: newName.trim(),
				password: newPassword,
				role: newRole
			});
			users = byName([...users, user]);
			adding = false;
			newName = '';
			newPassword = '';
			newRole = 'member';
			if (user.role === 'viewer') {
				notice = `${user.username} can look and can't change anything. To show them your spools, share your locations with them under Settings › Locations.`;
			}
		}, 'Could not add the account.');
	};

	const setRole = (u: User, role: Role) =>
		run(async () => {
			const updated = await api.setRole(u.id, role);
			users = users.map((x) => (x.id === updated.id ? updated : x));
			// Your own role changed: the rest of the app follows.
			if (updated.id === session.user?.id) session.user = updated;
			notice = `${updated.username} is now ${
				updated.role === 'admin' ? 'an admin' : updated.role === 'viewer' ? 'view only' : 'a member'
			}.`;
		}, 'Could not change the account.');

	const saveReset = (e: SubmitEvent, u: User) => {
		e.preventDefault();
		return run(async () => {
			await api.resetPassword(u.id, resetPassword);
			resetId = null;
			resetPassword = '';
			notice = `${u.username}'s password is changed, and they're signed out everywhere, and their API tokens are revoked.`;
		}, 'Could not reset the password.');
	};

	const remove = (u: User) =>
		run(async () => {
			await api.deleteUser(u.id);
			users = users.filter((x) => x.id !== u.id);
			removeId = null;
		}, 'Could not remove the account.');
</script>

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Accounts</h2>
	{#if loaded && !adding}
		<button type="button" class="btn-add" onclick={() => (adding = true)}>+ Add account</button>
	{/if}
</div>

{#if loaded}
	<label class="mt-3 flex items-start gap-3">
		<input
			type="checkbox"
			checked={registration}
			disabled={busy}
			onchange={toggleRegistration}
			class="mt-1 size-4 accent-accent-600"
		/>
		<span>
			<span class="block text-sm font-medium">Let people create their own accounts</span>
			<span class="block text-xs text-slate-500 dark:text-slate-400">
				When this is off, the login page has no sign-up, and only you can add accounts here.
				{#if registration && localNetwork}
					With sign-up open, think about turning off the next setting: anyone who signs up can make
					Rollcall connect to addresses on your network.
				{/if}
			</span>
		</span>
	</label>

	{#if hosting.hosted}
		<p class="mt-3 text-sm text-slate-600 dark:text-slate-300">{HOSTED_LOCAL_OFF}</p>
	{:else}
		<label class="mt-3 flex items-start gap-3">
			<input
				type="checkbox"
				checked={localNetwork}
				disabled={busy}
				onchange={toggleLocalNetwork}
				class="mt-1 size-4 accent-accent-600"
			/>
			<span>
				<span class="block text-sm font-medium">
					Let everyone connect to addresses on the local network
				</span>
				<span class="block text-xs text-slate-500 dark:text-slate-400">
					Printer connections and notifications (ntfy, Home Assistant, Gotify, webhooks) can point
					at your network. When this is off, only admins can do that; everyone else can use public
					addresses only.
				</span>
			</span>
		</label>
	{/if}

	<label class="mt-3 flex items-start gap-3">
		<input
			type="checkbox"
			checked={customerLinks}
			disabled={busy}
			onchange={toggleCustomerLinks}
			class="mt-1 size-4 accent-accent-600"
		/>
		<span>
			<span class="block text-sm font-medium">Let shops send customers a link to their quote</span>
			<span class="block text-xs text-slate-500 dark:text-slate-400">
				Anyone with the link sees that quote and can accept it, without signing in. For customers
				outside your network, this Rollcall has to be reachable from the internet. Turning this off
				stops every link at once.
			</span>
		</span>
	</label>

	<form onsubmit={saveQuota} class="mt-3 flex flex-wrap items-end gap-2">
		<label class="min-w-0 flex-1 sm:max-w-xs">
			<span class="block text-sm font-medium">Storage for each account (MB)</span>
			<input
				type="number"
				inputmode="numeric"
				min="1"
				max="1048576"
				step="1"
				placeholder="No limit"
				bind:value={quota}
				class="field mt-1 w-full"
			/>
		</label>
		<button type="submit" disabled={busy || quotaValue === savedQuota} class="btn-outline">
			Save
		</button>
		<span class="block w-full text-xs text-slate-500 dark:text-slate-400">
			The most room an account's photos and uploaded model files can take. Leave it empty for no
			limit. Nothing is deleted when an account is over it: it can't add more until it makes room.
		</span>
	</form>

	{#if adding}
		<form
			onsubmit={addUser}
			class="mt-3 grid gap-3 rounded-xl bg-slate-50 p-3 sm:grid-cols-[1fr_1fr_auto_auto] sm:items-end dark:bg-slate-800/50"
		>
			<label>
				<span class="field-label">Username</span>
				<input type="text" bind:value={newName} required maxlength="40" class="field mt-1 w-full" />
			</label>
			<label>
				<span class="field-label">Password</span>
				<input
					type="text"
					bind:value={newPassword}
					required
					minlength="12"
					autocomplete="off"
					class="field mt-1 w-full"
				/>
			</label>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-users-role" class="field-label">Role</label>
					<Help id="users.role" label="Role" />
				</span>
				<select id="{uid}-users-role" bind:value={newRole} class="field mt-1 w-full">
					{#each ROLES as r (r.value)}<option value={r.value}>{r.label}</option>{/each}
				</select>
			</div>
			<span class="flex gap-2">
				<button type="submit" disabled={busy} class="btn-primary px-3 py-1.5">Add</button>
				<button type="button" class="btn-outline" onclick={() => (adding = false)}>Cancel</button>
			</span>
			<span class="text-xs text-slate-500 sm:col-span-4 dark:text-slate-400">
				{ROLES.find((r) => r.value === newRole)?.hint}
			</span>
		</form>
	{/if}

	<ul class="mt-3 divide-y divide-slate-200 text-sm dark:divide-line-soft">
		{#each users as u (u.id)}
			{@const me = u.id === session.user?.id}
			<li class="py-2">
				<div class="flex flex-wrap items-center justify-between gap-2">
					<div>
						<span class="font-medium">{u.username}</span>
						{#if u.role === 'admin'}<span
								class="ml-1 rounded-full bg-accent-100 px-2 py-0.5 text-xs font-medium text-accent-800 dark:bg-accent-950 dark:text-accent-200"
							>
								Admin
							</span>{:else if u.role === 'viewer'}<span
								class="ml-1 rounded-full bg-slate-200 px-2 py-0.5 text-xs font-medium text-slate-800 dark:bg-slate-700 dark:text-slate-100"
							>
								View only
							</span>{/if}
						{#if me}<span class="text-xs text-slate-500 dark:text-slate-400"> (you)</span>{/if}
						<div class="text-xs text-slate-500 dark:text-slate-400">
							Joined {dayOf(u.created_at)}
						</div>
					</div>
					{#if removeId === u.id}
						<span class="flex flex-wrap items-center gap-2">
							<span class="text-xs">Remove {u.username} and their whole inventory?</span>
							<button
								type="button"
								disabled={busy}
								class="rounded-lg bg-red-600 px-3 py-1.5 text-sm font-medium text-white"
								onclick={() => remove(u)}
							>
								Remove
							</button>
							<button type="button" class="btn-outline" onclick={() => (removeId = null)}>
								Keep
							</button>
						</span>
					{:else}
						<span class="flex flex-wrap gap-2">
							<select
								value={u.role}
								disabled={busy}
								aria-label="Role of {u.username}"
								title={ROLES.find((r) => r.value === u.role)?.hint}
								onchange={async (e) => {
									const picker = e.currentTarget;
									await setRole(u, picker.value as Role);
									// A refused change (the last admin, say) puts the picker back.
									picker.value = users.find((x) => x.id === u.id)?.role ?? u.role;
								}}
								class="rounded-lg border-0 bg-white py-1.5 pr-8 pl-3 text-sm font-medium ring-1 ring-line-strong disabled:opacity-50 dark:bg-slate-800"
							>
								{#each ROLES as r (r.value)}<option value={r.value}>{r.label}</option>{/each}
							</select>
							{#if !me}
								<button
									type="button"
									class="btn-outline"
									onclick={() => {
										resetId = resetId === u.id ? null : u.id;
										resetPassword = '';
									}}
								>
									Reset password
								</button>
								<button type="button" class="btn-outline" onclick={() => (removeId = u.id)}>
									Remove
								</button>
							{/if}
						</span>
					{/if}
				</div>
				{#if resetId === u.id}
					<form onsubmit={(e) => saveReset(e, u)} class="mt-2 flex items-end gap-2">
						<label class="min-w-0 flex-1">
							<span class="field-label">New password for {u.username}</span>
							<input
								type="text"
								bind:value={resetPassword}
								required
								minlength="12"
								autocomplete="off"
								class="field mt-1 w-full"
							/>
						</label>
						<button type="submit" disabled={busy} class="btn-primary px-3 py-1.5">Set</button>
					</form>
				{/if}
			</li>
		{/each}
	</ul>
	<dl
		class="mt-3 grid gap-x-2 gap-y-1 text-xs text-slate-500 sm:grid-cols-[auto_1fr] dark:text-slate-400"
	>
		{#each ROLES as r (r.value)}
			<dt class="font-semibold text-slate-700 dark:text-slate-200">{r.label}</dt>
			<dd>{r.hint}</dd>
		{/each}
	</dl>
{/if}
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
