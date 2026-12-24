<script lang="ts">
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import {
		foreignOpenSpool,
		locationIdFromRecords,
		ndefReader,
		nfcError,
		nfcSupported,
		spoolIdFromRecords,
		tagSerial
	} from '#lib/util/nfc.ts';
	import { readOpenSpool, type OpenSpoolRead } from '#lib/util/openspoolMatch.ts';
	import NfcToast from './NfcToast.svelte';
	import OpenSpoolMatchDialog from './OpenSpoolMatchDialog.svelte';
	import { onMount } from 'svelte';

	let {
		class: className = '',
		onLocation,
		onSpool
	}: {
		class?: string;
		/** A location's tag was read; without it, the spool list opens filtered to it. */
		onLocation?: (id: string) => void;
		/**
		 * A spool's tag was read. With it, the spool's page doesn't open and the
		 * scan goes on, for the next tag (a stocktake).
		 */
		onSpool?: (id: string) => void;
	} = $props();

	let supported = $state(false);
	let status = $state<string | null>(null);
	// An OpenSpool tag Rollcall didn't write, for picking its spool.
	let foreign = $state<OpenSpoolRead | null>(null);
	/** That tag's serial number, to link to the spool picked for it. */
	let foreignSerial = $state<string | null>(null);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return stop;
	});

	function stop() {
		abort?.abort();
		abort = null;
	}

	/** The spool a tag is linked to by its serial number, if any. */
	async function linkedSpool(serial: string | undefined): Promise<string | null> {
		const uid = tagSerial(serial ?? '');
		if (!uid) return null;
		try {
			return (await api.spoolByTag(uid)).id;
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) return null;
			throw e;
		}
	}

	async function scan() {
		const reader = ndefReader();
		if (!reader) return;
		stop();
		const controller = new AbortController();
		abort = controller;
		status = 'Hold a spool’s or location’s NFC tag to the back of your phone…';
		// A tag held still is read again and again: one look-up at a time.
		let looking = false;
		reader.addEventListener('reading', async (e) => {
			if (controller.signal.aborted || looking) return;
			let id = spoolIdFromRecords(e.message.records, window.location.origin, BASE_PATH);
			const place = id
				? null
				: locationIdFromRecords(e.message.records, window.location.origin, BASE_PATH);
			if (place) {
				// Counting spools (`onSpool`), the scan goes on for their tags.
				if (onSpool && onLocation) {
					onLocation(place);
					return;
				}
				stop();
				status = null;
				if (onLocation) onLocation(place);
				else window.location.assign(`${BASE_PATH}/?location_id=${place}`);
				return;
			}
			// A tag that names neither may be linked to a spool by its serial.
			// The scan goes on while it looks, so another tag can be tried after.
			if (!id) {
				looking = true;
				try {
					id = await linkedSpool(e.serialNumber);
				} catch (err) {
					status = err instanceof ApiError ? err.message : 'Could not look the tag up.';
					return;
				} finally {
					looking = false;
				}
				if (controller.signal.aborted) return;
			}
			// Another app's OpenSpool tag, not linked yet: pick its spool,
			// which links the tag to it.
			const tag = id ? null : foreignOpenSpool(e.message.records);
			if (tag) {
				stop();
				status = null;
				foreignSerial = tagSerial(e.serialNumber ?? '');
				foreign = readOpenSpool(tag);
				return;
			}
			if (!id) {
				status =
					"That tag doesn't open a spool or location on this Rollcall. Link it on a spool's page.";
				return;
			}
			if (onSpool) {
				onSpool(id);
				status = 'Read. Hold the next tag to your phone, or close this when done.';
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
<OpenSpoolMatchDialog bind:tag={foreign} serial={foreignSerial} />
