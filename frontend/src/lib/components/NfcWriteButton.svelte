<script lang="ts">
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { ndefReader, nfcError, nfcSupported } from '#lib/util/nfc.ts';
	import { OPENSPOOL_MIME, openSpoolBytes, type OpenSpoolTag } from '#lib/util/openspool.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/**
	 * What a tag can hold: the spool as an OpenSpool tag, for a printer's
	 * reader, or `url`, the spool page's address, which any phone opens.
	 */
	let {
		tag,
		url,
		class: className = ''
	}: { tag: OpenSpoolTag; url: string; class?: string } = $props();

	type Kind = 'openspool' | 'link';

	let supported = $state(false);
	let choosing = $state(false);
	let menu = $state<HTMLElement | null>(null);
	let status = $state<string | null>(null);
	let waiting = $state(false);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return () => abort?.abort();
	});

	async function write(kind: Kind) {
		choosing = false;
		const reader = ndefReader();
		if (!reader) return;
		abort?.abort();
		abort = new AbortController();
		waiting = true;
		status = 'Hold an NFC tag to the back of your phone…';
		try {
			if (kind === 'openspool') {
				await reader.write(
					{
						records: [{ recordType: 'mime', mediaType: OPENSPOOL_MIME, data: openSpoolBytes(tag) }]
					},
					{ signal: abort.signal }
				);
				status = `Written as an OpenSpool tag: ${tag.brand} ${tag.type}, ${tag.min_temp}–${tag.max_temp}°C. Scan it in Rollcall to open this spool.`;
			} else {
				await reader.write(
					{ records: [{ recordType: 'url', data: url }] },
					{ signal: abort.signal }
				);
				status = 'Written as a link. Tapping the tag with any phone now opens this spool.';
			}
		} catch (e) {
			const name = (e as { name?: string })?.name;
			status =
				name === 'NetworkError' && kind === 'openspool'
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

<svelte:window
	onclick={(e) => {
		if (choosing && menu && !menu.contains(e.target as Node)) choosing = false;
	}}
	onkeydown={(e) => {
		if (e.key === 'Escape') choosing = false;
	}}
/>

{#if supported}
	<span class="relative" bind:this={menu}>
		<button
			type="button"
			class={className}
			onclick={() => (choosing = !choosing)}
			disabled={waiting}
			aria-expanded={choosing}
			aria-haspopup="menu"
		>
			<MenuIcon name="nfc" class="mr-1 inline size-4 align-[-3px]" />Write NFC tag
		</button>
		{#if choosing}
			<div
				class="absolute right-0 z-40 mt-2 w-72 rounded-xl bg-white p-1 text-left text-sm shadow-lg ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700"
				role="menu"
			>
				<button
					type="button"
					role="menuitem"
					class="block w-full rounded-lg px-3 py-2 text-left hover:bg-slate-100 dark:hover:bg-slate-700"
					onclick={() => write('openspool')}
				>
					<span class="font-semibold">For the printer (OpenSpool)</span>
					<span class="block text-xs text-slate-500 dark:text-slate-400">
						An OpenSpool reader sets the filament. Scan it in Rollcall to open the spool. NTAG215 or
						NTAG216.
					</span>
				</button>
				<button
					type="button"
					role="menuitem"
					class="block w-full rounded-lg px-3 py-2 text-left hover:bg-slate-100 dark:hover:bg-slate-700"
					onclick={() => write('link')}
				>
					<span class="font-semibold">Tap to open (link)</span>
					<span class="block text-xs text-slate-500 dark:text-slate-400">
						Any phone opens this spool's page when you tap it. Any NTAG sticker.
					</span>
				</button>
			</div>
		{/if}
	</span>
{/if}
{#if supported}<NfcToast text={status} onclose={close} />{/if}
