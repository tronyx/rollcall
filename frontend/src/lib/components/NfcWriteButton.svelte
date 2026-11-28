<script lang="ts">
	import { ndefReader, nfcError, nfcSupported } from '#lib/util/nfc.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/** The address the tag opens: the spool's page. */
	let { url, class: className = '' }: { url: string; class?: string } = $props();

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
		status = 'Hold an NFC tag to the back of your phone…';
		try {
			await reader.write({ records: [{ recordType: 'url', data: url }] }, { signal: abort.signal });
			status = 'Written. Tapping the tag now opens this spool.';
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
	<button type="button" class={className} onclick={write} disabled={waiting}>
		<span aria-hidden="true">📶</span> Write NFC tag
	</button>
{/if}
{#if status}<NfcToast text={status} onclose={close} />{/if}
