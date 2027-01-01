<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { copyText } from '#lib/util/clipboard.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ApiToken, NewApiToken, StorageUse, TokenScope } from '#lib/api/types.ts';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import { dateTime, dayOf, storageSize } from '#lib/util/format.ts';
	import {
		expiryNote,
		roleLabel,
		scopeLabel,
		TOKEN_LIFETIMES,
		TOKEN_SCOPES,
		tokenExpired
	} from '#lib/util/auth.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let tokens = $state<ApiToken[]>([]);
	// What this account's photos and model files take, when it could be read.
	let storage = $state<StorageUse | null>(null);
	const storagePct = $derived(
		storage?.quota_bytes
			? Math.min(100, Math.round((storage.used_bytes / storage.quota_bytes) * 100))
			: null
	);
	let tokenName = $state('');
	// What a new token may do, and for how many days (0: no expiry).
	let tokenScope = $state<TokenScope>('write');
	let tokenDays = $state(0);
	// A view-only account's tokens only read; a member has no admin features to give.
	const scopes = $derived(
		viewOnly()
			? TOKEN_SCOPES.filter((s) => s.value === 'read')
			: session.user?.is_admin
				? TOKEN_SCOPES
				: TOKEN_SCOPES.filter((s) => s.value !== 'full')
	);
	const scope = $derived(scopes.find((s) => s.value === tokenScope) ?? scopes[0]);
	let created = $state<NewApiToken | null>(null);
	let copied = $state<'yes' | 'no' | null>(null);
	let confirmToken = $state<string | null>(null);

	let current = $state('');
	let next = $state('');
	let pwSaved = $state(false);
	// The browser may fill in the current one: only a new one is a change.
	unsaved(() => !!next, 'your password');
	unsaved(() => !!tokenName.trim(), 'the new token');

	let busy = $state(false);
	let error = $state<string | null>(null);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	onMount(async () => {
		// Only for showing: the page works without it.
		api
			.storage()
			.then((s) => (storage = s))
			.catch(() => {});
		try {
			tokens = await api.tokens();
		} catch (e) {
			error = message(e, 'Could not load your API tokens.');
		}
	});

	async function changePassword(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		pwSaved = false;
		try {
			await api.changePassword(current, next);
			current = '';
			next = '';
			pwSaved = true;
		} catch (err) {
			error = message(err, 'Could not change the password.');
		} finally {
			busy = false;
		}
	}

	async function createToken(e: SubmitEvent) {
		e.preventDefault();
		if (!tokenName.trim()) return;
		busy = true;
		error = null;
		try {
			created = await api.createToken({
				name: tokenName.trim(),
				scope: scope.value,
				...(tokenDays > 0 ? { expires_in_days: tokenDays } : {})
			});
			tokens = [...tokens, created];
			tokenName = '';
			copied = null;
		} catch (err) {
			error = message(err, 'Could not create the token.');
		} finally {
			busy = false;
		}
	}

	async function deleteToken(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteToken(id);
			tokens = tokens.filter((t) => t.id !== id);
			if (created?.id === id) created = null;
			confirmToken = null;
		} catch (err) {
			error = message(err, 'Could not delete the token.');
		} finally {
			busy = false;
		}
	}

	async function copy() {
		if (!created) return;
		copied = (await copyText(created.secret)) ? 'yes' : 'no';
	}

	async function signOut() {
		await api.logout().catch(() => {});
		session.user = null;
		await goto(resolve('/login'));
	}
</script>

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Your account</h2>
	<button type="button" class="btn-outline" onclick={signOut}>Sign out</button>
</div>
<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
	Signed in as <strong>{session.user?.username}</strong>{session.user?.role === 'member'
		? ''
		: ` (${roleLabel(session.user?.role).toLowerCase()})`}.
	{#if viewOnly()}You can look around, but this account can't change anything.{/if}
</p>
{#if storage}
	<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
		{#if storage.quota_bytes != null}
			Your photos and uploaded model files take
			<strong>{storageSize(storage.used_bytes)}</strong> of the
			{storageSize(storage.quota_bytes)} each account has on this server.
		{:else}
			Your photos and uploaded model files take
			<strong>{storageSize(storage.used_bytes)}</strong>.
		{/if}
	</p>
	{#if storagePct != null}
		<div
			class="mt-2 h-2 max-w-sm overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800"
			role="progressbar"
			aria-label="Storage used"
			aria-valuemin="0"
			aria-valuemax="100"
			aria-valuenow={storagePct}
		>
			<div
				class="h-full rounded-full {storagePct >= 90 ? 'bg-red-600' : 'bg-accent-600'}"
				style:width="{storagePct}%"
			></div>
		</div>
		{#if storagePct >= 90}
			<Notice kind="warning" class="mt-2 max-w-sm">
				{storagePct >= 100 ? 'Your storage is full.' : 'Your storage is almost full.'} Delete photos or
				model files you no longer need to make room.
			</Notice>
		{/if}
	{/if}
{/if}

<div class="mt-4 grid gap-6 md:grid-cols-2">
	<form onsubmit={changePassword} class="space-y-3">
		<h3 class="text-sm font-semibold">Change your password</h3>
		<label class="block">
			<span class="field-label">Current password</span>
			<input
				type="password"
				bind:value={current}
				autocomplete="current-password"
				required
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block">
			<span class="field-label">New password</span>
			<input
				type="password"
				bind:value={next}
				autocomplete="new-password"
				required
				minlength="12"
				class="field mt-1 w-full"
			/>
		</label>
		<div class="flex items-center gap-3">
			<button type="submit" disabled={busy} class="btn-primary">Change password</button>
			{#if pwSaved}<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">
					Changed. Other devices are signed out, and your API tokens and Spoolman addresses are
					revoked.
				</span>{/if}
		</div>
	</form>

	<div class="space-y-3">
		<h3 class="text-sm font-semibold">API tokens</h3>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			For scripts, such as the slicer's print logger (<code>--token</code>). A token does what you
			let it and never more than your account can, so keep it private and delete ones you don't use.
		</p>
		{#if created}
			<div class="space-y-2 rounded-lg p-3 text-sm {NOTICE_TINT}" role="status">
				<p class="flex items-start gap-2">
					<NoticeIcon kind="success" class="mt-px" />
					<span>
						Copy the token for <strong>{created.name}</strong> now. It won't be shown again.
					</span>
				</p>
				<div class="flex gap-2">
					<code
						class="min-w-0 flex-1 overflow-x-auto rounded bg-white px-2 py-1 text-xs whitespace-nowrap select-all dark:bg-slate-900"
					>
						{created.secret}
					</code>
					<button type="button" class="btn-outline" onclick={copy}>
						{copied === 'yes' ? 'Copied' : copied === 'no' ? 'Select it to copy' : 'Copy'}
					</button>
				</div>
			</div>
		{/if}
		{#if tokens.length}
			<ul class="divide-y divide-slate-200 text-sm dark:divide-line-soft">
				{#each tokens as t (t.id)}
					<li class="flex flex-wrap items-center justify-between gap-2 py-2">
						<div class="min-w-0">
							<div class="font-medium">
								{t.name}
								{#if tokenExpired(t)}<span
										class="ml-1 rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800 dark:bg-red-950 dark:text-red-200"
									>
										Expired
									</span>{/if}
							</div>
							<div class="text-xs text-slate-500 dark:text-slate-400">
								{scopeLabel(t.scope)} ·
								{t.last_used_at ? `Last used ${dateTime(t.last_used_at)}` : 'Not used yet'}
								{#if expiryNote(t, dayOf)}· {expiryNote(t, dayOf)}{/if}
							</div>
						</div>
						{#if confirmToken === t.id}
							<ConfirmInline
								{busy}
								onconfirm={() => deleteToken(t.id)}
								oncancel={() => (confirmToken = null)}
							/>
						{:else}
							<button type="button" class="btn-outline" onclick={() => (confirmToken = t.id)}>
								Delete
							</button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
		<form onsubmit={createToken} class="space-y-2">
			<label class="block">
				<span class="field-label">Token name</span>
				<input
					type="text"
					bind:value={tokenName}
					placeholder="OrcaSlicer on the desktop"
					class="field mt-1 w-full"
				/>
			</label>
			<div class="grid grid-cols-2 gap-2">
				<div class="block">
					<span class="flex items-center gap-1">
						<label for="{uid}-tokens-scope" class="field-label">It can</label>
						<Help id="tokens.scope" label="What the token can do" />
					</span>
					<select
						id="{uid}-tokens-scope"
						value={scope.value}
						disabled={scopes.length < 2}
						onchange={(e) => (tokenScope = e.currentTarget.value as TokenScope)}
						class="field mt-1 w-full"
					>
						{#each scopes as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
					</select>
				</div>
				<label class="block">
					<span class="field-label">It lasts</span>
					<select bind:value={tokenDays} class="field mt-1 w-full">
						{#each TOKEN_LIFETIMES as l (l.days)}<option value={l.days}>{l.label}</option>{/each}
					</select>
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				{scope.hint}
				{tokenDays > 0
					? 'After its last day it stops working, and you make a new one.'
					: 'It works until you delete it or change your password.'}
			</p>
			<button type="submit" disabled={busy || !tokenName.trim()} class="btn-primary">Create</button>
		</form>
	</div>
</div>
{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
