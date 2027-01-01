<script lang="ts">
	// What you can make from a spool: an NFC tag, a label, a picture to share.
	import { resolve } from '$app/paths';
	import type { Filament, Spool } from '#lib/api/types.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import NfcWriteButton from '#lib/components/NfcWriteButton.svelte';
	import FindItMenu from '#lib/components/FindItMenu.svelte';
	import { spoolTerms } from '#lib/util/findIt.ts';
	import { openSpoolTag } from '#lib/util/openspool.ts';
	import { shareImage, spoolCard } from '#lib/util/shareCard.ts';

	let {
		spool,
		filament,
		onchanged
	}: {
		spool: Spool | null;
		filament: Filament | null;
		/** The spool, after a tag written for it was linked to it. */
		onchanged?: (s: Spool) => void;
	} = $props();

	let sharing = $state(false);
	let shareNote = $state<string | null>(null);

	async function share() {
		if (!spool) return;
		sharing = true;
		shareNote = null;
		try {
			const blob = await spoolCard(spool);
			const name = `${spool.brand_name} ${spool.color_name}`.replace(/[^\w -]+/g, '').trim();
			const how = await shareImage(blob, `${name || 'spool'}.png`, spool.color_name);
			if (how === 'saved') shareNote = 'Saved the image.';
		} catch (e) {
			shareNote = e instanceof Error ? e.message : 'Could not make the image.';
		} finally {
			sharing = false;
		}
	}
</script>

<div class="mb-4 flex items-center justify-end gap-3">
	{#if shareNote}<span class="text-sm text-slate-600 dark:text-slate-300" role="status">
			{shareNote}
		</span>{/if}
	{#if spool}
		<span class="flex flex-wrap justify-end gap-2">
			<FindItMenu
				what={{
					terms: spoolTerms(spool),
					brand: spool.brand_name,
					vendor: spool.vendor,
					sourceUrl: filament?.source_url
				}}
				filamentId={spool.filament_id}
			/>
			<NfcWriteButton
				spoolId={spool.id}
				onlinked={onchanged}
				url={window.location.origin + resolve('/spools/[id]', { id: spool.id })}
				tag={openSpoolTag({
					...spool,
					nozzle_temp_min_c: filament?.nozzle_temp_min_c ?? null,
					nozzle_temp_max_c: filament?.nozzle_temp_max_c ?? null,
					bed_temp_min_c: filament?.bed_temp_min_c ?? null,
					bed_temp_max_c: filament?.bed_temp_max_c ?? null
				})}
				class="btn-outline font-semibold text-slate-700 dark:text-slate-200"
			/>
			<a
				href="{resolve('/labels')}?ids={spool.id}"
				class="btn-outline font-semibold text-slate-700 dark:text-slate-200 inline-flex items-center gap-1.5"
			>
				<MenuIcon name="tag" class="size-4" />Print label
			</a>
			<button
				type="button"
				class="btn-outline font-semibold text-slate-700 dark:text-slate-200"
				onclick={share}
				disabled={sharing}
			>
				{sharing ? 'Making image…' : 'Share image'}
			</button>
		</span>
	{/if}
</div>
