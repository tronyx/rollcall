<script lang="ts">
	import { onMount } from 'svelte';
	import Notice from './Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Phone } from '#lib/api/types.ts';
	import { qrPath } from '#lib/util/label.ts';

	let phone = $state<Phone | null>(null);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			phone = await api.phone();
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Could not find this PC's address.";
		}
	});

	const address = $derived(phone?.addresses[0]);
	const others = $derived(phone?.addresses.slice(1) ?? []);
	const qr = $derived(address ? qrPath(address, 4) : null);
	const quiet = 'text-sm text-slate-600 dark:text-slate-300';
</script>

{#if error}
	<Notice kind="error">{error}</Notice>
{:else if !phone}
	<p class={quiet}>Looking up this PC's address…</p>
{:else if !phone.network}
	<Notice kind="info">Only this PC can open Rollcall now.</Notice>
	<p class="mt-3 {quiet}">
		To let phones and other devices on your home network open it, right-click the Rollcall icon near
		the clock on this PC and choose <strong>Use on your phone</strong>. Windows asks for an
		administrator.
	</p>
{:else if !address || !qr}
	<Notice kind="info">This PC isn't on a home network.</Notice>
	<p class="mt-3 {quiet}">
		Connect it to the Wi-Fi or network your phone uses, then open this page again.
	</p>
{:else}
	<div class="flex flex-col gap-5 sm:flex-row sm:items-center">
		<!-- Black on white in the dark theme too: some cameras can't read it otherwise. -->
		<svg
			viewBox="0 0 {qr.size} {qr.size}"
			class="size-48 shrink-0 rounded-xl ring-1 ring-line"
			shape-rendering="crispEdges"
			role="img"
			aria-label="QR code for {address}"
		>
			<rect width={qr.size} height={qr.size} fill="#fff" />
			<path d={qr.d} fill="#000" />
		</svg>
		<div class="min-w-0">
			<p class={quiet}>
				Connect your phone to the same network as this PC. Then point its camera at the code, or
				type this address in its browser:
			</p>
			<p class="mt-2 font-mono text-lg font-semibold break-all">{address}</p>
			{#if others.length}
				<p class="mt-3 {quiet}">
					If that doesn't open, this PC also has {others.length === 1
						? 'another address'
						: 'other addresses'}:
				</p>
				<ul class="mt-1 font-mono text-sm break-all">
					{#each others as other (other)}<li>{other}</li>{/each}
				</ul>
			{/if}
		</div>
	</div>
	<ul class="mt-5 list-disc space-y-1.5 pl-5 {quiet}">
		<li>This PC has to be on and awake. Rollcall doesn't answer while it sleeps.</li>
		<li>
			Scanning barcodes with the phone's camera and writing NFC tags need a secure (HTTPS) address,
			which this one isn't. Everything else works.
		</li>
		<li>
			If your phone can't open it, right-click the Rollcall icon near the clock and choose
			<strong>Use on your phone</strong>: it says when Windows blocks the network.
		</li>
	</ul>
{/if}
