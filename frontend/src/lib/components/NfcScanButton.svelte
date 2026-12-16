<script lang="ts">
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { BASE_PATH } from '#lib/api/client.ts';
	import {
		foreignOpenSpool,
		locationIdFromRecords,
		ndefReader,
		nfcError,
		nfcSupported,
		spoolIdFromRecords
	} from '#lib/util/nfc.ts';
	import { readOpenSpool, type OpenSpoolRead } from '#lib/util/openspoolMatch.ts';
	import NfcToast from './NfcToast.svelte';
	import OpenSpoolMatchDialog from './OpenSpoolMatchDialog.svelte';
	import { onMount } from 'svelte';

	let {
		class: className = '',
		onLocation
	}: {
		class?: string;
		/** A location's tag was read; without it, the spool list opens filtered to it. */
		onLocation?: (id: string) => void;
	} = $props();

	let supported = $state(false);
	let status = $state<string | null>(null);
	// An OpenSpool tag Rollcall didn't write, for picking its spool.
	let foreign = $state<OpenSpoolRead | null>(null);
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
		status = 'Hold a spool’s or location’s NFC tag to the back of your phone…';
		reader.addEventListener('reading', (e) => {
			if (controller.signal.aborted) return;
			const id = spoolIdFromRecords(e.message.records, window.location.origin, BASE_PATH);
			const place = id
				? null
				: locationIdFromRecords(e.message.records, window.location.origin, BASE_PATH);
			if (place) {
				stop();
				status = null;
				if (onLocation) onLocation(place);
				else window.location.assign(`${BASE_PATH}/?location_id=${place}`);
				return;
			}
			const tag = id ? null : foreignOpenSpool(e.message.records);
			if (tag) {
				stop();
				status = null;
				foreign = readOpenSpool(tag);
				return;
			}
			if (!id) {
				status = "That tag doesn't open a spool or location on this Rollcall. Try another.";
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
		<MenuIcon name="nfc" class="size-5" /><span class="sr-only md:not-sr-only md:ml-1">
			Scan tag
		</span>
	</button>
{/if}
{#if supported}<NfcToast text={status} onclose={close} />{/if}
<OpenSpoolMatchDialog bind:tag={foreign} />
