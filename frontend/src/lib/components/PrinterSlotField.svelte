<script lang="ts">
	// Which printer slot a new spool is loaded into, if any: every slot of
	// your printers in one list, grouped by printer.
	import { onMount } from 'svelte';
	import { connectionOf, loadPrinters, printerList } from '#lib/state/printers.svelte.ts';
	import { slotChoices } from '#lib/util/shelf.ts';

	let {
		value = $bindable('')
	}: {
		/** "printerId:slot", or '' for not loaded. */
		value: string;
	} = $props();

	const uid = $props.id();

	onMount(() => {
		loadPrinters();
	});

	const printers = $derived(printerList.printers);
	const occupant = (printerId: string, slot: number) =>
		printers.find((p) => p.id === printerId)?.loaded?.find((l) => l.slot === slot) ?? null;
	const replaces = $derived.by(() => {
		if (!value) return null;
		const [printerId, slot] = value.split(':');
		return occupant(printerId, Number(slot));
	});
</script>

{#if printers.length}
	<label class="block">
		<span class="field-label">Printer slot</span>
		<select bind:value class="field mt-1 w-full" aria-describedby="{uid}-replaces">
			<option value="">Not loaded</option>
			{#each printers as p (p.id)}
				<optgroup label={p.name}>
					{#each slotChoices(p, connectionOf(p.id)) as c (c.slot)}
						{@const o = occupant(p.id, c.slot)}
						<option value="{p.id}:{c.slot}">
							{printers.length === 1 ? c.label : `${p.name} · ${c.label}`}{o ? ` (${o.name})` : ''}
						</option>
					{/each}
				</optgroup>
			{/each}
		</select>
	</label>
	{#if replaces}
		<p id="{uid}-replaces" class="text-xs text-amber-800 dark:text-amber-300" role="status">
			Replaces {replaces.name}, which goes back to the shelf.
		</p>
	{/if}
{/if}
