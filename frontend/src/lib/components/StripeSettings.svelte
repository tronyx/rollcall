<script lang="ts">
	// The Stripe key payment links are made with: a restricted one, tried at
	// Stripe before it's saved.
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { StripeStatus } from '#lib/api/types.ts';
	import { onMount } from 'svelte';
	import ConfirmInline from './ConfirmInline.svelte';

	let status = $state<StripeStatus | null>(null);
	let key = $state('');
	let editing = $state(false);
	let removing = $state(false);
	/** Removing it failed, as when a link couldn't be closed. */
	let stuck = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);

	unsaved(() => editing && !!key.trim(), 'your Stripe key');

	function take(s: StripeStatus) {
		status = s;
		key = '';
		editing = !s.connected;
		removing = false;
		stuck = false;
	}

	onMount(async () => {
		try {
			take(await api.stripe());
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the Stripe settings.';
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		note = null;
		try {
			take(await api.saveStripe({ secret_key: key }));
			note = 'Stripe took the key. An order’s Payments card can make a link now.';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the key.';
		} finally {
			busy = false;
		}
	}

	async function remove(anyway: boolean) {
		busy = true;
		error = null;
		note = null;
		try {
			await api.removeStripe(anyway);
			take(await api.stripe());
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't remove it.";
			removing = false;
			stuck = true;
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="mb-1 font-semibold">Stripe</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	Make a payment link for an order’s balance or deposit. It goes on the invoice with a QR code, and
	a payment on it is recorded by itself, with Stripe’s fee. Stripe is told the amount and the
	invoice’s or order’s number, and nothing about your customer. Rollcall never gives money back. <a
		class="link-action"
		href="https://docs.rollcallapp.dev/orders/#stripe-payment-links"
		target="_blank"
		rel="noopener"
	>
		How to set it up
	</a>
</p>

{#if status}
	{#if status.connected}
		<p class="text-sm">
			Connected with the {status.live ? '' : 'test '}key ending in <code>{status.key_ending}</code>.
			{#if status.open_links}
				{status.open_links === 1 ? '1 link is' : `${status.open_links} links are`} waiting for a payment.
			{/if}
		</p>
		{#if !status.live}
			<p class="mt-1 text-sm text-amber-800 dark:text-amber-300">
				This is a test key: its links take test cards and no real money. The payments are still
				recorded on your orders, with a note.
			</p>
		{/if}
	{:else if status.key_ending}
		<p class="mb-3 text-sm text-amber-800 dark:text-amber-300">
			The key isn’t saved here any more, as after restoring a backup. Enter it again, or a new one
			of the same Stripe account.
		</p>
	{/if}
	{#if status.last_error}
		<p class="mt-1 text-sm text-amber-800 dark:text-amber-300" role="status">
			{status.last_error}
		</p>
	{/if}

	{#if editing}
		<ol
			class={[
				'mb-3 list-decimal space-y-1 pl-5 text-sm text-slate-700 dark:text-slate-300',
				status.connected && 'mt-4'
			]}
		>
			<li>
				In
				<a
					href="https://dashboard.stripe.com/apikeys"
					target="_blank"
					rel="external noopener noreferrer"
					class="link-action"
				>
					Stripe’s API keys
				</a>, create a <strong>restricted</strong> key.
			</li>
			<li>
				Let it <strong>write</strong> Payment Links and Checkout Sessions, and
				<strong>read</strong> Payment Intents, Charges and Balance Transactions. Leave the rest at None.
			</li>
			<li>Copy the key here. Stripe may show it only once.</li>
		</ol>
		<form onsubmit={save} class="grid gap-3">
			<label class="block">
				<span class="field-label">Restricted key</span>
				<input
					type="password"
					bind:value={key}
					required
					maxlength="300"
					autocomplete="off"
					placeholder="rk_live_… or rk_test_…"
					class="field mt-1 w-full font-mono"
				/>
			</label>
			<div class="flex items-center gap-3">
				<button type="submit" class="btn-primary" disabled={busy}>
					{busy ? 'Trying the key…' : 'Connect'}
				</button>
				{#if status.connected}
					<button
						type="button"
						class="btn-outline"
						onclick={() => {
							take(status!);
							error = null;
						}}
					>
						Cancel
					</button>
				{/if}
			</div>
		</form>
	{/if}
	{#if status.key_ending && !(editing && status.connected)}
		<div class="mt-3 flex flex-wrap items-center gap-3 text-sm">
			{#if status.connected}
				<button
					type="button"
					class="link-action"
					onclick={() => {
						editing = true;
						error = null;
					}}
				>
					Change the key
				</button>
			{/if}
			{#if removing}
				<ConfirmInline
					message="Close the open links and forget the key? Recorded payments stay."
					confirm="Remove"
					{busy}
					onconfirm={() => remove(false)}
					oncancel={() => (removing = false)}
				/>
			{:else if stuck}
				<ConfirmInline
					message="Forget the key anyway? A link still open can be paid, and that payment won’t show here."
					confirm="Remove anyway"
					{busy}
					onconfirm={() => remove(true)}
					oncancel={() => {
						stuck = false;
						error = null;
					}}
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
