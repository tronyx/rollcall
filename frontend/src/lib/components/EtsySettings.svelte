<script lang="ts">
	// Your Etsy shop's orders come in by themselves: your own Etsy app's
	// keystring and shared secret, signing in to the shop, and reading the
	// orders now or every 15 minutes.
	import { notSignIn, secretField } from '#lib/autofill.ts';
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { EtsyStatus } from '#lib/api/types.ts';
	import { copyText } from '#lib/util/clipboard.ts';
	import { etsyCallbackUrl, syncSummary } from '#lib/util/etsy.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import EtsyFees from './EtsyFees.svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let status = $state<EtsyStatus | null>(null);
	let keystring = $state('');
	let secret = $state('');
	let autoSync = $state(true);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);
	let copied = $state(false);
	let editing = $state(false);

	const callback = etsyCallbackUrl(location.origin, resolve('/etsy'));

	unsaved(
		() =>
			changed(
				{ keystring, secret, autoSync },
				status && { keystring: status.keystring, secret: '', autoSync: status.auto_sync ?? true }
			),
		'your Etsy app'
	);

	function take(s: EtsyStatus) {
		status = s;
		keystring = s.keystring ?? '';
		autoSync = s.auto_sync ?? true;
		secret = '';
		editing = !s.keystring;
	}

	onMount(async () => {
		try {
			take(await api.etsy());
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the Etsy settings.';
		}
	});

	async function run(what: () => Promise<void>, failed: string) {
		busy = true;
		error = null;
		note = null;
		try {
			await what();
		} catch (e) {
			error = e instanceof ApiError ? e.message : failed;
		} finally {
			busy = false;
		}
	}

	function save(e: SubmitEvent) {
		e.preventDefault();
		return run(async () => {
			take(
				await api.saveEtsy({
					keystring,
					shared_secret: secret || null,
					auto_sync: autoSync
				})
			);
			note = 'Saved';
		}, 'Could not save your Etsy app.');
	}

	function connect() {
		return run(async () => {
			const { url } = await api.etsyConnect(callback);
			location.href = url;
		}, "Couldn't start signing in to Etsy.");
	}

	function sync() {
		return run(async () => {
			const r = await api.etsySync();
			status = r.status;
			note = syncSummary(r.added, r.updated);
		}, "Couldn't read your Etsy orders.");
	}

	function setAuto(e: Event) {
		const on = (e.currentTarget as HTMLInputElement).checked;
		return run(async () => {
			take(await api.saveEtsy({ keystring: status?.keystring ?? '', auto_sync: on }));
		}, "Couldn't change it.");
	}

	function remove() {
		if (!confirm('Forget your Etsy app and the sign-in to your shop? Orders from Etsy stay.'))
			return;
		return run(async () => {
			await api.removeEtsy();
			take(await api.etsy());
		}, "Couldn't remove it.");
	}

	async function copy() {
		copied = await copyText(callback);
		setTimeout(() => (copied = false), 2000);
	}
</script>

<h2 class="mb-1 font-semibold">Etsy</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	Your Etsy orders come in by themselves, every 15 minutes: each paid order with its buyer as a
	customer and their address, already paid. Orders shipped or cancelled on Etsy move on here too.
	Rollcall only reads your shop. <a
		class="link-action"
		href="https://docs.rollcallapp.dev/orders/#-etsy"
		target="_blank"
		rel="noopener"
	>
		How to set it up
	</a>
</p>

{#if status}
	{#if status.connected}
		<p class="text-sm">
			Connected to <span class="font-medium">{status.shop_name}</span>.
			{#if status.synced_at}Orders last read {dateTime(status.synced_at)}.{/if}
		</p>
		{#if status.last_error}
			<p class="mt-1 text-sm text-amber-800 dark:text-amber-300" role="status">
				{status.last_error}
			</p>
		{/if}
		<div class="mt-3 flex flex-wrap items-center gap-3">
			<button type="button" class="btn-primary" disabled={busy} onclick={sync}>
				Read orders now
			</button>
			<label class="inline-flex items-center gap-2 text-sm">
				<input
					type="checkbox"
					checked={status.auto_sync}
					disabled={busy}
					onchange={setAuto}
					class="size-4 rounded accent-accent-600"
				/>
				Every 15 minutes
			</label>
		</div>
		<EtsyFees {status} onsaved={(s) => (status = s)} />
	{:else if status.keystring && !editing}
		{#if status.last_error}
			<p class="mb-2 text-sm text-amber-800 dark:text-amber-300" role="status">
				{status.last_error}
			</p>
		{/if}
		<p class="text-sm">
			Your app <code>{status.keystring}</code> is saved. Sign in to Etsy and allow Rollcall to read your
			shop's orders.
		</p>
		<div class="mt-3">
			<button type="button" class="btn-primary" disabled={busy} onclick={connect}>
				Connect to Etsy
			</button>
		</div>
	{/if}

	{#if editing}
		<ol class="mb-3 list-decimal space-y-1 pl-5 text-sm text-slate-700 dark:text-slate-300">
			<li>
				At <a
					class="link-action"
					href="https://www.etsy.com/developers/register-seller-app"
					target="_blank"
					rel="noopener"
				>
					etsy.com/developers
				</a>, create a seller app for your shop.
			</li>
			<li>
				Add this as its callback URL:
				<span class="mt-1 flex flex-wrap items-center gap-2">
					<code class="break-all">{callback}</code>
					<button type="button" class="btn-outline !min-h-0 !py-1 text-xs" onclick={copy}>
						{copied ? 'Copied' : 'Copy'}
					</button>
				</span>
			</li>
			<li>Copy the app's keystring and shared secret here.</li>
		</ol>
		<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
			<div class="block">
				<span class="flex items-center gap-1">
					<label for="{uid}-etsy-keystring" class="field-label">Keystring</label>
					<Help id="etsy.keystring" label="Keystring" />
				</span>
				<input
					id="{uid}-etsy-keystring"
					bind:value={keystring}
					required
					maxlength="100"
					{...notSignIn}
					spellcheck="false"
					class="field mt-1 w-full font-mono"
				/>
			</div>
			<label class="block">
				<span class="field-label">Shared secret</span>
				<input
					type="password"
					bind:value={secret}
					maxlength="200"
					{...secretField}
					placeholder={status.has_secret && keystring === status.keystring ? 'Saved' : ''}
					required={!(status.has_secret && keystring === status.keystring)}
					class="field mt-1 w-full font-mono"
				/>
			</label>
			<div class="flex items-center gap-3 sm:col-span-2">
				<button type="submit" class="btn-primary" disabled={busy}>Save</button>
				{#if status.keystring}
					<button type="button" class="btn-outline" onclick={() => take(status!)}>Cancel</button>
				{/if}
			</div>
		</form>
	{:else}
		<p class="mt-3 flex flex-wrap gap-3 text-sm">
			<button type="button" class="link-action" onclick={() => (editing = true)}>
				Change the app
			</button>
			<button type="button" class="link-action" onclick={remove}>Remove</button>
		</p>
	{/if}
{/if}
{#if note}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{note}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
