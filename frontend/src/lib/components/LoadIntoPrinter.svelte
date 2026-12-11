<script lang="ts">
	// Loads a spool into one of your printers' slots: pick the printer and
	// the slot, told first when the slot already holds another spool (that
	// one goes back to the shelf).
	import { onMount } from 'svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { connectionOf, loadPrinters, printerList } from '#lib/state/printers.svelte.ts';
	import { slotChoices } from '#lib/util/shelf.ts';

	let {
		spool,
		onplaced,
		oncancel
	}: {
		spool: Pick<Spool, 'id' | 'color_name' | 'spool_count'>;
		/** With the id of the spool now in the slot: another one when the entry held several. */
		onplaced?: (placedId: string) => void | Promise<void>;
		oncancel?: () => void;
	} = $props();

	let printerId = $state('');
	let slot = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	const uid = $props.id();

	onMount(() => {
		loadPrinters();
	});

	const printers = $derived(printerList.printers);
	const printer = $derived(printers.find((p) => p.id === printerId) ?? null);
	const choices = $derived(printer ? slotChoices(printer, connectionOf(printer.id)) : []);
	const occupant = (n: number) =>
		printer?.loaded?.find((l) => l.slot === n && l.spool_id !== spool.id) ?? null;
	const replaces = $derived(slot === '' ? null : occupant(Number(slot)));

	// Starts on the default printer (listed first), and on its first empty slot.
	$effect(() => {
		if (!printerId && printers[0]) printerId = printers[0].id;
	});
	$effect(() => {
		if (!choices.some((c) => String(c.slot) === slot)) {
			const free = choices.find((c) => !occupant(c.slot)) ?? choices[0];
			slot = free ? String(free.slot) : '';
		}
	});

	async function load(e: SubmitEvent) {
		e.preventDefault();
		if (!printerId || slot === '') return;
		busy = true;
		error = null;
		try {
			const slots = await api.setPrinterSlot(printerId, Number(slot), spool.id);
			await loadPrinters(true);
			const placed = slots.find((x) => String(x.slot) === slot)?.spool_id ?? spool.id;
			await onplaced?.(placed);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not load it into the printer.';
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={load} class="relative z-10 grid gap-2 text-sm">
	<div class="flex flex-wrap items-end gap-2">
		{#if printers.length > 1}
			<label class="min-w-0 flex-1">
				<span class="field-label">Printer</span>
				<select class="field mt-1 w-full" bind:value={printerId} disabled={busy}>
					{#each printers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
				</select>
			</label>
		{/if}
		<label class="min-w-0 flex-1">
			<span class="field-label">
				{printers.length === 1 ? `Slot on ${printers[0].name}` : 'Slot'}
			</span>
			<select
				class="field mt-1 w-full"
				bind:value={slot}
				disabled={busy}
				aria-describedby="{uid}-replaces"
			>
				{#each choices as c (c.slot)}
					{@const o = occupant(c.slot)}
					<option value={String(c.slot)}>{c.label}{o ? ` (${o.name})` : ''}</option>
				{/each}
			</select>
		</label>
	</div>
	{#if replaces}
		<p id="{uid}-replaces" class="text-xs text-amber-800 dark:text-amber-300" role="status">
			Replaces {replaces.name}, which goes back to the shelf.
		</p>
	{/if}
	{#if spool.spool_count > 1}
		<p class="text-xs text-slate-600 dark:text-slate-300">
			One of the {spool.spool_count} spools goes in as its own entry; the rest stay where they are.
		</p>
	{/if}
	<div class="flex gap-2">
		<button type="submit" class="btn-primary flex-1" disabled={busy || slot === ''}>
			{busy ? 'Loading…' : replaces ? 'Swap it in' : 'Load it'}
		</button>
		<button type="button" class="btn-outline flex-1" disabled={busy} onclick={() => oncancel?.()}>
			Cancel
		</button>
	</div>
	{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
</form>
