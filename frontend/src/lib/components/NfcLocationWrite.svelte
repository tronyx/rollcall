<script lang="ts">
	import { BASE_PATH } from '#lib/api/client.ts';
	import { locationTagUrl, ndefReader, nfcError, nfcSupported } from '#lib/util/nfc.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/** Writes a location's link to an NFC tag: tapping it shows the spools there. */
	let { id, name, class: className = '' }: { id: string; name: string; class?: string } = $props();

	let supported = $state(false);
	let status = $state<string | null>(null);
	let waiting = $state(false);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return () => abort?.abort();
	});

	async function write() {
		const reader = ndefReader();
		if (!reader) return;
		abort?.abort();
		abort = new AbortController();
		waiting = true;
		status = `Hold an NFC tag for ${name} to the back of your phone…`;
		try {
			await reader.write(
				{
					records: [{ recordType: 'url', data: locationTagUrl(id, location.origin, BASE_PATH) }]
				},
				{ signal: abort.signal }
			);
			status = `Written. Tapping it shows the spools in ${name}, and Move with a tag on a spool's page puts the spool here.`;
		} catch (e) {
			status = nfcError(e);
		} finally {
			waiting = false;
			abort = null;
		}
	}

	function close() {
		abort?.abort();
		status = null;
	}
</script>

{#if supported}
	<button
		type="button"
		class={className}
		onclick={write}
		disabled={waiting}
		aria-label="Write an NFC tag for {name}"
	>
		NFC tag
	</button>
{/if}
{#if supported}<NfcToast text={status} onclose={close} />{/if}
