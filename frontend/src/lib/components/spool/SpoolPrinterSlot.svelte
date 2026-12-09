<script lang="ts">
	// Which printer slot the spool is in. Filament only comes off a spool
	// that's in one: one in none is on the shelf (dry boxes included). Put
	// it in a printer, or take it out and back to the shelf.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Printer, PrinterConnection, Spool } from '#lib/api/types.ts';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import { slotChoices, slotName } from '#lib/util/shelf.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	let printers = $state<Printer[]>([]);
	let connections = $state<PrinterConnection[]>([]);
	let picking = $state(false);
	let printerId = $state('');
	let slot = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			[printers, connections] = await Promise.all([api.printers(), api.printerConnections()]);
		} catch {
			// Without them there's nothing to pick; the rest of the page still works.
		}
	});

	const connectionOf = (id: string) => connections.find((c) => c.printer_id === id) ?? null;
	const choices = $derived.by(() => {
		const p = printers.find((x) => x.id === printerId);
		return p ? slotChoices(p, connectionOf(p.id)) : [];
	});
	$effect(() => {
		// A new printer starts on its first slot.
		if (!choices.some((c) => String(c.slot) === slot))
			slot = choices[0] ? String(choices[0].slot) : '';
	});

	function startPicking() {
		error = null;
		printerId = printers[0]?.id ?? '';
		picking = true;
	}

	async function putIn() {
		if (!printerId || slot === '') return;
		busy = true;
		error = null;
		try {
			const slots = await api.setPrinterSlot(printerId, Number(slot), spool.id);
			picking = false;
			// An entry of several gives one of its spools to the slot, as an
			// entry of its own: the page moves to that one.
			const placed = slots.find((x) => String(x.slot) === slot)?.spool_id;
			if (placed && placed !== spool.id) {
				await goto(resolve('/spools/[id]', { id: placed }) + '?split=1');
			} else await view.reload();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not put it in the printer.';
		} finally {
			busy = false;
		}
	}

	async function backToShelf() {
		busy = true;
		error = null;
		try {
			view.spool = await api.shelveSpool(spool.id);
			await view.reload();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not put it back on the shelf.';
		} finally {
			busy = false;
		}
	}
</script>

{#if printers.length > 0}
	<div class="col-span-full">
		<span class="field-label">Printer</span>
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
					On the shelf. Filament only comes off a spool that's in a printer.
				</span>
				<button type="button" class="btn-outline" disabled={busy} onclick={startPicking}>
					Put in printer
				</button>
			</div>
		{:else}
			<div class="mt-1 flex flex-wrap items-end gap-2 text-sm">
				<label>
					<span class="sr-only">Printer</span>
					<select class="field" bind:value={printerId} disabled={busy}>
						{#each printers as p (p.id)}
							<option value={p.id}>{p.name}</option>
						{/each}
					</select>
				</label>
				<label>
					<span class="sr-only">Slot</span>
					<select class="field" bind:value={slot} disabled={busy}>
						{#each choices as c (c.slot)}
							<option value={String(c.slot)}>{c.label}</option>
						{/each}
					</select>
				</label>
				<button type="button" class="btn-primary" disabled={busy || slot === ''} onclick={putIn}>
					Put it in
				</button>
				<button type="button" class="btn-outline" disabled={busy} onclick={() => (picking = false)}>
					Cancel
				</button>
			</div>
			{#if spool.spool_count > 1}
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					One of the {spool.spool_count} spools goes in the printer as its own entry; the rest stay on
					the shelf.
				</p>
			{/if}
		{/if}
		{#if error}<p class="mt-1 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	</div>
{/if}
