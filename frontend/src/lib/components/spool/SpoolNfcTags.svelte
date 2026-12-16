<script lang="ts">
	// The NFC tags on a spool, by serial number, as a row of "This spool".
	// Scanning any of them opens the spool. "Link a tag" scans one and adds
	// it; a tag that's on another spool moves only once you say so.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { ndefReader, nfcError, nfcSupported, shortSerial, tagSerial } from '#lib/util/nfc.ts';
	import { onMount } from 'svelte';

	let {
		spool,
		canEdit,
		onchanged,
		onstatus
	}: {
		spool: Spool;
		canEdit: boolean;
		onchanged: (s: Spool) => void;
		/**
		 * What to say while scanning, or null: for the page to show in its
		 * NfcToast, which can't go in the list this row is part of. Its Close
		 * calls `stop`.
		 */
		onstatus?: (text: string | null) => void;
	} = $props();

	let supported = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** A scanned tag that's on another spool, waiting for "Move it?". */
	let asking = $state<{ uid: string; from: string } | null>(null);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return stop;
	});

	const say = (text: string | null) => onstatus?.(text);

	/** Stops scanning, as the message's Close does. */
	export function stop() {
		abort?.abort();
		abort = null;
	}

	async function link(uid: string, move: boolean) {
		busy = true;
		error = null;
		try {
			onchanged(await api.linkSpoolTag(spool.id, uid, move));
			asking = null;
			say(move ? 'Moved the tag to this spool.' : 'Linked. Scanning the tag opens this spool.');
		} catch (e) {
			if (e instanceof ApiError && e.code === 'tag_on_other_spool') {
				const other = e.data?.spool as { name?: string } | null | undefined;
				asking = { uid, from: other?.name ?? 'another spool' };
				say(null);
			} else {
				say(null);
				error = e instanceof ApiError ? e.message : 'Could not link the tag.';
			}
		} finally {
			busy = false;
		}
	}

	async function scan() {
		const reader = ndefReader();
		if (!reader) return;
		stop();
		asking = null;
		error = null;
		const controller = new AbortController();
		abort = controller;
		say('Hold the NFC tag to the back of your phone…');
		reader.addEventListener('reading', (e) => {
			if (controller.signal.aborted) return;
			const uid = tagSerial(e.serialNumber ?? '');
			if (!uid) {
				say("Couldn't read that tag's serial number. Try another tag.");
				return;
			}
			stop();
			link(uid, false);
		});
		reader.addEventListener('readingerror', () => {
			say("Couldn't read that tag. Hold it still and try again.");
		});
		try {
			await reader.scan({ signal: controller.signal });
		} catch (e) {
			say(nfcError(e));
			abort = null;
		}
	}

	async function remove(uid: string) {
		busy = true;
		error = null;
		try {
			onchanged(await api.unlinkSpoolTag(spool.id, uid));
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not remove the tag.';
		} finally {
			busy = false;
		}
	}
</script>

{#if spool.tag_uids.length > 0 || (canEdit && supported)}
	<dt class="text-slate-500 dark:text-slate-400">NFC tags</dt>
	<dd class="space-y-1">
		{#if spool.tag_uids.length > 0}
			<ul class="flex flex-wrap gap-x-3 gap-y-1">
				{#each spool.tag_uids as uid (uid)}
					<li class="inline-flex items-center gap-1.5">
						<span class="font-mono text-xs" title={uid}>{shortSerial(uid)}</span>
						{#if canEdit}
							<button
								type="button"
								class="text-xs font-semibold text-orange-700 disabled:opacity-50 dark:text-orange-400"
								aria-label="Remove tag {shortSerial(uid)}"
								disabled={busy}
								onclick={() => remove(uid)}
							>
								Remove
							</button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
		{#if asking}
			<ConfirmInline
				message="Move it from {asking.from}?"
				confirm="Move"
				cancel="Keep it there"
				{busy}
				onconfirm={() => asking && link(asking.uid, true)}
				oncancel={() => (asking = null)}
			/>
		{:else if canEdit && supported}
			<button type="button" class="link-action" disabled={busy} onclick={scan}> Link a tag </button>
		{/if}
		{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	</dd>
{/if}
