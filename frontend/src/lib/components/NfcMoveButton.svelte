<script lang="ts">
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { BASE_PATH } from '#lib/api/client.ts';
	import { locationIdFromRecords, ndefReader, nfcError, nfcSupported } from '#lib/util/nfc.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/** Scans a location's NFC tag and hands over the location it names. */
	let {
		onLocation,
		class: className = ''
	}: { onLocation: (id: string) => Promise<string | null>; class?: string } = $props();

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
		status = 'Hold the NFC tag of the location it goes in to the back of your phone…';
		reader.addEventListener('reading', async (e) => {
			if (controller.signal.aborted) return;
			const id = locationIdFromRecords(e.message.records, window.location.origin, BASE_PATH);
			if (!id) {
				status = "That isn't a location's tag. Write one under Settings › Locations.";
				return;
			}
			stop();
			status = await onLocation(id);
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
	<button type="button" class={className} onclick={scan}>
		<MenuIcon name="nfc" class="mr-1 inline size-4 align-[-3px]" />Move with a tag
	</button>
{/if}
{#if supported}<NfcToast text={status} onclose={close} />{/if}
