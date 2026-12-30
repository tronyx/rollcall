<script lang="ts">
	// Your own WooCommerce store's orders come in by themselves: the store's
	// address and a key that can only read, and reading the orders now or
	// every 15 minutes.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { WooStatus } from '#lib/api/types.ts';
	import { syncSummary } from '#lib/util/etsy.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { onMount } from 'svelte';
	import ConfirmInline from './ConfirmInline.svelte';

	let status = $state<WooStatus | null>(null);
	let url = $state('');
	let key = $state('');
	let secret = $state('');
	let editing = $state(false);
	let removing = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);

	unsaved(
		() =>
			editing &&
			changed({ url, key, secret }, { url: status?.store_url ?? '', key: '', secret: '' }),
		'your WooCommerce store'
	);

	function take(s: WooStatus) {
		status = s;
		url = s.store_url ?? '';
		key = '';
		secret = '';
		editing = !s.connected;
		removing = false;
	}

	onMount(async () => {
		try {
			take(await api.woo());
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the WooCommerce settings.';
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
				await api.saveWoo({
					store_url: url,
					consumer_key: key,
					consumer_secret: secret,
					auto_sync: status?.auto_sync || !status?.connected
				})
			);
			note = 'Your store took the key. Read its orders now, or wait for the next read.';
		}, 'Could not save your store.');
	}

	function sync() {
		return run(async () => {
			try {
				const r = await api.wooSync();
				status = r.status;
				note = syncSummary(r.added, r.updated);
			} catch (e) {
				// It says when the read was tried, and why it failed.
				status = await api.woo().catch(() => status);
				if (!status?.last_error) throw e;
			}
		}, "Couldn't read your store's orders.");
	}

	function setAuto(e: Event & { currentTarget: HTMLInputElement }) {
		const box = e.currentTarget;
		return run(async () => {
			try {
				status = await api.saveWoo({ store_url: status?.store_url ?? '', auto_sync: box.checked });
			} catch (err) {
				box.checked = !box.checked;
				throw err;
			}
		}, "Couldn't change it.");
	}

	function remove() {
		return run(async () => {
			await api.removeWoo();
			take(await api.woo());
		}, "Couldn't remove it.");
	}
</script>

<h2 class="mb-1 font-semibold">WooCommerce</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	Orders from your own WooCommerce store come in by themselves, every 15 minutes, with their
	customer, addresses and payment. Orders paid, completed or cancelled at the store move on here
	too. Rollcall only reads your store. <a
		class="link-action"
		href="https://docs.rollcallapp.dev/orders/#-woocommerce"
		target="_blank"
		rel="noopener"
	>
		How to set it up
	</a>
</p>

{#if status}
	{#if status.connected}
		<p class="text-sm">
			Connected to <span class="font-medium">{status.store_name || status.store_url}</span>
			{#if status.store_name}<span class="break-all">({status.store_url})</span>{/if}
			with the key ending in <code>{status.key_ending}</code>.
			{#if status.synced_at}Orders last read {dateTime(status.synced_at)}.{/if}
		</p>
	{:else if status.store_url}
		<p class="mb-3 text-sm text-amber-800 dark:text-amber-300">
			The key's secret isn't saved here any more, as after restoring a backup. Enter the key again.
		</p>
	{/if}
	{#if status.last_error}
		<p class="mt-1 text-sm text-amber-800 dark:text-amber-300" role="status">
			{status.last_error}
		</p>
	{/if}
	{#if status.connected}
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
	{/if}

	{#if editing}
		<ol
			class={[
				'mb-3 list-decimal space-y-1 pl-5 text-sm text-slate-700 dark:text-slate-300',
				status.connected && 'mt-4'
			]}
		>
			<li>In your store's WordPress, open WooCommerce › Settings › Advanced › REST API.</li>
			<li>Add a key with <strong>Read</strong> permission, for a user who can see orders.</li>
			<li>Copy its consumer key and consumer secret here. WooCommerce shows them only once.</li>
		</ol>
		<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
			<label class="block sm:col-span-2">
				<span class="field-label">Store address</span>
				<input
					bind:value={url}
					required
					maxlength="400"
					inputmode="url"
					autocomplete="off"
					autocapitalize="off"
					spellcheck="false"
					placeholder="https://shop.example.com"
					class="field mt-1 w-full"
				/>
			</label>
			<label class="block">
				<span class="field-label">Consumer key</span>
				<input
					bind:value={key}
					required
					maxlength="100"
					autocomplete="off"
					autocapitalize="off"
					spellcheck="false"
					placeholder="ck_…"
					class="field mt-1 w-full font-mono"
				/>
			</label>
			<label class="block">
				<span class="field-label">Consumer secret</span>
				<input
					type="password"
					bind:value={secret}
					required
					maxlength="100"
					autocomplete="off"
					placeholder="cs_…"
					class="field mt-1 w-full font-mono"
				/>
			</label>
			<div class="flex items-center gap-3 sm:col-span-2">
				<button type="submit" class="btn-primary" disabled={busy}>
					{busy ? 'Trying the key…' : 'Connect'}
				</button>
				{#if status.connected}
					<button type="button" class="btn-outline" onclick={() => take(status!)}>Cancel</button>
				{/if}
			</div>
		</form>
	{/if}
	{#if status.store_url && !(editing && status.connected)}
		<div class="mt-3 flex flex-wrap items-center gap-3 text-sm">
			{#if status.connected}
				<button type="button" class="link-action" onclick={() => (editing = true)}>
					Change the store or key
				</button>
			{/if}
			{#if removing}
				<ConfirmInline
					message="Forget the store and its key? Its orders stay."
					confirm="Remove"
					{busy}
					onconfirm={remove}
					oncancel={() => (removing = false)}
				/>
			{:else}
				<button type="button" class="link-action" onclick={() => (removing = true)}>Remove</button>
			{/if}
		</div>
	{/if}
{/if}
{#if note}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{note}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
