<script lang="ts">
	import { ndefReader, nfcError, nfcSupported } from '#lib/util/nfc.ts';
	import { OPENSPOOL_MIME, openSpoolBytes, type OpenSpoolTag } from '#lib/util/openspool.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/** What the tag holds: the spool as an OpenSpool tag. */
	let { tag, class: className = '' }: { tag: OpenSpoolTag; class?: string } = $props();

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
			await reader.write(
				{ records: [{ recordType: 'mime', mediaType: OPENSPOOL_MIME, data: openSpoolBytes(tag) }] },
				{ signal: abort.signal }
			);
			status = `Written as an OpenSpool tag: ${tag.brand} ${tag.type}, ${tag.min_temp}–${tag.max_temp}°C. Scan it in Rollcall to open this spool.`;
		} catch (e) {
			const name = (e as { name?: string })?.name;
			status =
				name === 'NetworkError'
					? "Couldn't write the tag. OpenSpool tags need an NTAG215 or NTAG216 (an NTAG213 is too small). Hold it still and try again."
					: nfcError(e);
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
