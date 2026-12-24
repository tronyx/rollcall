<script lang="ts">
	// Where the spool is and what state it's in, changed on the spot. A move
	// into a place that is full asks what to do with what's there.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import type { DryingSession, Location, MovedSpools, Spool } from '#lib/api/types.ts';
	import DryingDialog from '#lib/components/DryingDialog.svelte';
	import MoveDialog from '#lib/components/MoveDialog.svelte';
	import NfcMoveButton from '#lib/components/NfcMoveButton.svelte';
	import SpoolPrinterSlot from '#lib/components/spool/SpoolPrinterSlot.svelte';
	import { printerList } from '#lib/state/printers.svelte.ts';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import {
		inTreeOrder,
		locationLabel,
		locationPath,
		roomFor,
		roomNote
	} from '#lib/util/locations.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import { statusChoices } from '#lib/util/spoolList.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	// A spool in a printer slot is at the printer (the row below says which).
	// Its location stays as its home: where Back to shelf puts it, the Shelf
	// when it has none.
	const loaded = $derived(printerList.printers.length > 0 && spool.in_printers.length > 0);
	// Your Shelf, when the spool is yours: a loaded one with no home goes
	// back to it, so the picker shows it picked.
	const shelf = $derived(spool.owner_username ? undefined : view.locations.find((l) => l.is_shelf));
	const picked = $derived(spool.location_id ?? (loaded && shelf ? shelf.id : ''));

	// A move into a full location, waiting for what to do about it.
	let moveTarget = $state<Location | null>(null);
	let moveOpen = $state(false);
	$effect(() => view.hold('move', moveOpen));

	/** A location's tag was scanned: put the spool there. */
	async function moveTo(id: string): Promise<string | null> {
		const l = view.locations.find((x) => x.id === id);
		if (!l) return "That tag is for a location you can't put spools in.";
		if (spool.location_id === id) return `It's already in ${l.name}.`;
		if (askAboutRoom(l)) return `${l.name} is full: choose what to do.`;
		return (await view.quickSave({ location_id: id }))
			? `Moved to ${locationPath(l, view.locations)}.`
			: view.actionError;
	}

	/** Whether a move there needs a word first; opens the dialog for it if so. */
	function askAboutRoom(l: Location): boolean {
		if (roomFor(l, Math.max(1, spool.spools_left)) === 'room') return false;
		moveTarget = l;
		moveOpen = true;
		return true;
	}

	/** The location picker: straight there when there is room, a word first when not. */
	function pickLocation(select: HTMLSelectElement) {
		const to = select.value || null;
		const l = to ? view.locations.find((x) => x.id === to) : null;
		if (l && askAboutRoom(l)) {
			// Not moved yet: the picker goes back to where the spool is.
			select.value = picked;
			return;
		}
		view.quickSave({ location_id: to });
	}

	// Drying asks how long and in which dryer before the status changes.
	let dryOpen = $state(false);
	$effect(() => view.hold('dry', dryOpen));

	function pickStatus(select: HTMLSelectElement) {
		const status = select.value as Spool['status'];
		if (status === 'drying') {
			// Not drying yet: the picker stays where it was until it starts.
			select.value = spool.status;
			dryOpen = true;
			return;
		}
		view.quickSave({ status });
	}

	function dryingStarted(made: DryingSession[]) {
		// One spool of a sealed entry of several goes in on its own entry.
		const mine = made[0]?.spool_id ?? spool.id;
		if (mine !== spool.id) goto(resolve('/spools/[id]', { id: mine }) + '?split=1');
		else view.reload();
	}

	function moved(result: MovedSpools) {
		view.spool = result.spool;
		// The entries beside this one may have changed; the locations' counts
		// follow by themselves.
		view.reload();
	}
</script>

<div
	class="mt-4 grid grid-cols-1 gap-2 border-t border-slate-100 pt-3 sm:grid-cols-2 dark:border-line-soft"
>
	<label>
		<span class="field-label"> Status </span>
		<select
			class="field w-full mt-1"
			value={spool.status}
			disabled={view.busy}
			onchange={(e) => pickStatus(e.currentTarget)}
		>
			{#each statusChoices(spool.status) as st (st.value)}
				<option value={st.value}>{st.label}</option>
			{/each}
		</select>
	</label>
	<label>
		<span class="field-label">{loaded ? 'Goes back to' : 'Location'}</span>
		<select
			class="field w-full mt-1"
			value={picked}
			disabled={view.busy}
			onchange={(e) => pickLocation(e.currentTarget)}
		>
			{#if !loaded}
				<option value="">None</option>
			{:else if !shelf}
				<!-- Someone else's spool: their Shelf may not be in your list. -->
				<option value="">The Shelf</option>
			{/if}
			{#each inTreeOrder(view.locations) as { location: l } (l.id)}
				<option value={l.id}>
					{locationLabel(l, view.locations)}{l.id === picked ? '' : roomNote(l)}
				</option>
			{/each}
		</select>
	</label>
	<SpoolPrinterSlot {view} {spool} />
	<NfcMoveButton
		class="col-span-full justify-self-start text-sm font-medium text-accent-700 hover:underline dark:text-accent-400"
		onLocation={moveTo}
	/>
</div>

<DryingDialog
	bind:open={dryOpen}
	spools={[{ id: spool.id, name: spoolLabel(spool) }]}
	onstarted={dryingStarted}
/>
<MoveDialog
	bind:open={moveOpen}
	{spool}
	to={moveTarget}
	locations={view.locations}
	onMoved={moved}
/>
