<script lang="ts">
	// Which printer slot the spool is in. Filament only comes off a spool
	// that's loaded in one: one in none is on the shelf (dry boxes
	// included). Load it into a printer, or take it out and back to the shelf.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import LoadIntoPrinter from '#lib/components/LoadIntoPrinter.svelte';
	import { connectionOf, loadPrinters, printerList } from '#lib/state/printers.svelte.ts';
	import { slotName } from '#lib/util/shelf.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	let picking = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(() => {
		loadPrinters();
	});

	async function placed(placedId: string) {
		picking = false;
		// An entry of several gives one of its spools to the slot, as an
		// entry of its own: the page moves to that one.
		if (placedId !== spool.id) await goto(resolve('/spools/[id]', { id: placedId }) + '?split=1');
		else await view.reload();
	}

	async function backToShelf() {
		busy = true;
		error = null;
		try {
			view.spool = await api.shelveSpool(spool.id);
			await loadPrinters(true);
			await view.reload();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not put it back on the shelf.';
		} finally {
			busy = false;
		}
	}
</script>

{#if printerList.printers.length > 0}
	<div class="col-span-full">
		<!-- A loaded spool is there, whatever its home: it reads as its location. -->
		<span class="field-label">{spool.in_printers.length > 0 ? 'Location' : 'Printer'}</span>
		{#if spool.in_printers.length > 0}
			<div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
				<span>
					In {spool.in_printers
						.map((p) => `${p.printer_name} · ${slotName(p.slot, connectionOf(p.printer_id))}`)
						.join(', ')}
				</span>
				<button type="button" class="btn-outline" disabled={busy} onclick={backToShelf}>
					Back to shelf
				</button>
			</div>
		{:else if !picking}
			<div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
				<span class="text-slate-600 dark:text-slate-300">
					Not loaded. Filament only comes off a spool that's loaded in a printer.
				</span>
				<button type="button" class="btn-outline" onclick={() => (picking = true)}>
					Load into printer
				</button>
			</div>
		{:else}
			<div class="mt-1 max-w-md">
				<LoadIntoPrinter {spool} onplaced={placed} oncancel={() => (picking = false)} />
			</div>
		{/if}
		{#if error}<p class="mt-1 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	</div>
{/if}
