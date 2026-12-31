<script lang="ts">
	import { api, errorText } from '../api.ts';
	import Message from './Message.svelte';

	let { trust, onpaired }: { trust: boolean; onpaired: () => void } = $props();
	const uid = $props.id();

	let address = $state('');
	let code = $state('');
	let pem = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		busy = true;
		try {
			const body: { address: string; code: string; trust_pem?: string } = {
				address: address.trim(),
				code: code.trim()
			};
			if (pem.trim()) body.trust_pem = pem.trim();
			await api.pair(body);
			code = '';
			onpaired();
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={submit} class="space-y-4">
	<p class="text-sm text-slate-600 dark:text-slate-400">
		In Rollcall, open Settings › Apps and printers and add a Rollcall Connector. Rollcall shows its
		address and a pairing code to enter here.
	</p>
	<div>
		<label for="{uid}-address" class="field-label">Rollcall's address</label>
		<input
			id="{uid}-address"
			type="text"
			inputmode="url"
			bind:value={address}
			aria-describedby="{uid}-address-help"
			autocomplete="url"
			spellcheck="false"
			required
			placeholder="https://rollcall.example.com"
			class="field mt-1 w-full"
		/>
		<p id="{uid}-address-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			It starts with https://. Plain HTTP isn't supported.
		</p>
	</div>
	<div>
		<label for="{uid}-code" class="field-label">Pairing code</label>
		<input
			id="{uid}-code"
			type="text"
			bind:value={code}
			aria-describedby="{uid}-code-help"
			autocomplete="off"
			autocapitalize="characters"
			spellcheck="false"
			required
			placeholder="XXXX-XXXX-XXXX"
			class="field mt-1 w-full font-mono uppercase"
		/>
		<p id="{uid}-code-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			The code works once, for 10 minutes.
		</p>
	</div>
	<div>
		<label for="{uid}-pem" class="field-label">Rollcall's certificate</label>
		<textarea
			id="{uid}-pem"
			bind:value={pem}
			aria-describedby="{uid}-pem-help"
			rows="4"
			spellcheck="false"
			placeholder="-----BEGIN CERTIFICATE-----"
			class="field mt-1 w-full font-mono text-xs"></textarea>
		<p id="{uid}-pem-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			Optional. Only needed when Rollcall's certificate isn't from a public authority: paste the
			certificate authority's certificate, or Rollcall's own self-signed one, in PEM form.
			{#if trust}
				A certificate from the last pairing is saved. Leave this empty to remove it.
			{/if}
		</p>
	</div>
	{#if error}<Message kind="error">{error}</Message>{/if}
	<button type="submit" disabled={busy} class="btn-primary">{busy ? 'Pairing' : 'Pair'}</button>
</form>
