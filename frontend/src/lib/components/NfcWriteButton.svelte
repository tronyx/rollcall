<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import {
		ndefReader,
		nfcError,
		nfcSupported,
		tagSerial,
		writeAndReadSerial,
		type NdefRecordInit
	} from '#lib/util/nfc.ts';
	import { OPENSPOOL_MIME, openSpoolBytes, type OpenSpoolTag } from '#lib/util/openspool.ts';
	import NfcToast from './NfcToast.svelte';
	import { onMount } from 'svelte';

	/**
	 * What a tag can hold: the spool as an OpenSpool tag, for a printer's
	 * reader, or `url`, the spool page's address, which any phone opens.
	 * The tag written is also linked to spool `spoolId` by its serial number,
	 * and `onlinked` gets the spool with it.
	 */
	let {
		tag,
		url,
		spoolId,
		onlinked,
		class: className = ''
	}: {
		tag: OpenSpoolTag;
		url: string;
		spoolId: string;
		onlinked?: (s: Spool) => void;
		class?: string;
	} = $props();

	type Kind = 'openspool' | 'link';

	let supported = $state(false);
	let choosing = $state(false);
	let menu = $state<HTMLElement | null>(null);
	let opener = $state<HTMLButtonElement | null>(null);

	const items = () => [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

	/** Opened from the keyboard or not, the first choice has the focus. */
	function focusFirst(node: HTMLElement) {
		node.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
	}

	/** Arrow keys, Home and End move between the choices, as in any menu. */
	function menuKeys(e: KeyboardEvent) {
		const all = items();
		const at = all.indexOf(document.activeElement as HTMLElement);
		const to =
			e.key === 'ArrowDown'
				? (at + 1) % all.length
				: e.key === 'ArrowUp'
					? (at - 1 + all.length) % all.length
					: e.key === 'Home'
						? 0
						: e.key === 'End'
							? all.length - 1
							: null;
		if (to !== null) {
			e.preventDefault();
			all[to]?.focus();
		} else if (e.key === 'Escape') {
			e.stopPropagation();
			choosing = false;
			opener?.focus();
		} else if (e.key === 'Tab') choosing = false;
	}
	let status = $state<string | null>(null);
	let waiting = $state(false);
	let abort: AbortController | null = null;

	onMount(() => {
		supported = nfcSupported();
		return () => abort?.abort();
	});

	/**
	 * Links the written tag to the spool. The tag now names this spool, so
	 * a tag that was linked to another one moves here without asking; what
	 * that was is said. Returns what to add to the message.
	 */
	async function link(serial: string | null): Promise<string> {
		const uid = tagSerial(serial ?? '');
		if (!uid) return '';
		try {
			const linked = await api.linkSpoolTag(spoolId, uid);
			onlinked?.(linked);
			return '';
		} catch (e) {
			if (!(e instanceof ApiError) || e.code !== 'tag_on_other_spool') {
				return ' Its serial number could not be linked to this spool.';
			}
			const other = (e.data?.spool as { name?: string } | null)?.name ?? 'another spool';
			try {
				const moved = await api.linkSpoolTag(spoolId, uid, true);
				onlinked?.(moved);
				return ` It no longer opens ${other}.`;
			} catch {
				return ' Its serial number could not be linked to this spool.';
			}
		}
	}

	async function write(kind: Kind) {
		choosing = false;
		const reader = ndefReader();
		if (!reader) return;
		abort?.abort();
		abort = new AbortController();
		waiting = true;
		status = 'Hold an NFC tag to the back of your phone…';
		const records: NdefRecordInit[] =
			kind === 'openspool'
				? [{ recordType: 'mime', mediaType: OPENSPOOL_MIME, data: openSpoolBytes(tag) }]
				: [{ recordType: 'url', data: url }];
		try {
			const serial = await writeAndReadSerial(reader, { records }, abort.signal, () => {
				status = 'Keep holding the tag to your phone…';
			});
			const written =
				kind === 'openspool'
					? `Written as an OpenSpool tag: ${tag.brand} ${tag.type}, ${tag.min_temp}–${tag.max_temp}°C. Scan it in Rollcall to open this spool.`
					: 'Written as a link. Tapping the tag with any phone now opens this spool.';
			status = written + (await link(serial));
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
			bind:this={opener}
			onclick={() => (choosing = !choosing)}
			onkeydown={(e) => {
				if (e.key === 'ArrowDown' && !choosing) {
					e.preventDefault();
					choosing = true;
				}
			}}
			disabled={waiting}
			aria-expanded={choosing}
			aria-haspopup="menu"
		>
			<MenuIcon name="nfc" class="mr-1 inline size-4 align-[-3px]" />Write NFC tag
		</button>
		{#if choosing}
			<div
				class="absolute right-0 z-40 mt-2 w-72 rounded-xl bg-white p-1 text-left text-sm shadow-lg ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-line-strong"
				role="menu"
				tabindex="-1"
				use:focusFirst
				onkeydown={menuKeys}
			>
				<button
					type="button"
					role="menuitem"
					tabindex="-1"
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
					tabindex="-1"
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
