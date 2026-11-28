<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { BASE_PATH } from '#lib/api/client.ts';
	import { ndefReader, nfcError, nfcSupported, recordTexts, spoolIdFrom } from '#lib/util/nfc.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	let { class: className = '' }: { class?: string } = $props();

	let supported = $state(false);
	let status = $state<string | null>(null);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return stop;
	});

	function stop() {
		abort?.abort();
		abort = null;
	}

	async function scan() {
		const reader = ndefReader();
		if (!reader) return;
		stop();
		const controller = new AbortController();
		abort = controller;
		status = 'Hold a spool’s NFC tag to the back of your phone…';
		reader.addEventListener('reading', (e) => {
			if (controller.signal.aborted) return;
			const id = recordTexts(e.message.records)
				.map((t) => spoolIdFrom(t, window.location.origin, BASE_PATH))
				.find((x) => x);
			if (!id) {
				status = "That tag doesn't open a spool on this Rollcall. Try another.";
				return;
			}
			stop();
			status = null;
			goto(resolve('/spools/[id]', { id }));
		});
		reader.addEventListener('readingerror', () => {
			status = "Couldn't read that tag. Hold it still and try again.";
		});
		try {
			await reader.scan({ signal: controller.signal });
		} catch (e) {
			status = nfcError(e);
			abort = null;
		}
	}

	function close() {
		stop();
		status = null;
	}
</script>

{#if supported}
	<button type="button" class={className} onclick={scan} title="Scan an NFC tag">
		<span aria-hidden="true">📶</span><span class="sr-only md:not-sr-only md:ml-1">Scan tag</span>
	</button>
{/if}
{#if status}<NfcToast text={status} onclose={close} />{/if}
