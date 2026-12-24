<script lang="ts" module>
	import { api } from '#lib/api/client.ts';
	import { loadPrinters } from '#lib/state/printers.svelte.ts';
	import type { Spool } from '#lib/api/types.ts';

	/** Where the spool goes once it's saved, as the form says when Save is pressed. */
	export interface Placement {
		drying: boolean;
		dryerId: string;
		dryerSlot: number | null;
		temperature: number | null;
		minutes: number | null;
		printerSlot: string;
	}

	/**
	 * Puts the saved spool in the dryer or printer slot picked. Returns what
	 * went wrong, if anything: the spool is saved either way.
	 */
	export async function place(spool: Spool, to: Placement): Promise<string | null> {
		try {
			if (to.drying) {
				// The form's drying values, else the filament's (or its material's).
				await api.startDrying({
					spool_ids: [spool.id],
					temperature_c: to.temperature,
					planned_min: to.minutes,
					dryer_id: to.dryerId || null,
					slots:
						to.dryerId && to.dryerSlot != null
							? [{ spool_id: spool.id, slot: to.dryerSlot }]
							: undefined,
					note: null
				});
			} else if (to.printerSlot) {
				const [printerId, slot] = to.printerSlot.split(':');
				await api.setPrinterSlot(printerId, Number(slot), spool.id);
				await loadPrinters(true);
			}
			return null;
		} catch (err) {
			const why = err instanceof Error ? err.message : '';
			return to.drying
				? `The spool is saved, but drying didn't start${why ? `: ${why}` : '.'} Start it from the spool's page.`
				: `The spool is saved, but it couldn't be loaded into the printer${why ? `: ${why}` : '.'} Load it from the spool's page.`;
		}
	}
</script>

<script lang="ts">
	// A new spool's status and where it goes: a location, and besides it a
	// dryer, to dry now, or a printer slot. One spool only for those: each
	// takes a slot.
	import type { Location, SpoolStatus } from '#lib/api/types.ts';
	import {
		inTreeOrder,
		locationLabel,
		placeable,
		roomNote,
		shelfNote
	} from '#lib/util/locations.ts';
	import DryerSlotField from './DryerSlotField.svelte';
	import PrinterSlotField from './PrinterSlotField.svelte';

	let {
		status = $bindable(),
		locationId = $bindable(),
		dryerId = $bindable(),
		dryerSlot = $bindable(),
		full = $bindable(),
		printerSlot = $bindable(),
		several,
		shelf,
		locations,
		ownDrying
	}: {
		status: SpoolStatus;
		locationId: string;
		dryerId: string;
		dryerSlot: number | null;
		/** The dryer picked has no free slot. */
		full: boolean;
		/** "printerId:slot", or '' for not loaded. */
		printerSlot: string;
		/** More than one spool: they go on the shelf, not in a dryer or printer. */
		several: boolean;
		/** The Shelf, once it's known. */
		shelf: Location | null;
		locations: Location[];
		/** A drying temperature or time is filled in on the form. */
		ownDrying: boolean;
	} = $props();

	// A spool loaded into a printer is open.
	function setPrinterSlot(v: string) {
		printerSlot = v;
		if (v && status === 'sealed') status = 'active';
	}
</script>

<label>
	<span class="field-label">Status</span>
	<select bind:value={status} class="field mt-1 w-full">
		<!-- A spool going into a printer is open. -->
		{#if !printerSlot}<option value="sealed">Sealed</option>{/if}
		<option value="active">Open</option>
		<!-- One spool only: it takes a dryer slot. -->
		{#if !several}<option value="drying">Drying</option>{/if}
	</select>
</label>
<label>
	<span class="field-label">Location</span>
	<select bind:value={locationId} class="field mt-1 w-full">
		<option value="">None</option>
		{#if shelf && !locations.some((l) => l.id === shelf?.id)}
			<!-- Whatever the server says of it, this is the Shelf. -->
			<option value={shelf.id}>
				{shelf.name}{shelfNote({ name: shelf.name, is_shelf: true })}
			</option>
		{/if}
		{#each inTreeOrder(placeable(locations)) as { location: l } (l.id)}<option value={l.id}>
				{locationLabel(l, locations)}{roomNote(l)}
			</option>{/each}
	</select>
</label>
{#if status === 'drying'}
	<div class="col-span-2 space-y-2">
		<DryerSlotField bind:dryerId bind:slot={dryerSlot} bind:full />
		<p class="text-xs text-slate-500 dark:text-slate-400">
			{#if ownDrying}
				It dries at the drying temperature and for the drying time above, and starts once it's
				saved.
			{:else}
				It dries at what the filament or its material says, and starts once it's saved. Fill in
				Drying above to set your own.
			{/if}
		</p>
	</div>
{:else if !several}
	<div class="col-span-2">
		<PrinterSlotField bind:value={() => printerSlot, setPrinterSlot} />
	</div>
{/if}
