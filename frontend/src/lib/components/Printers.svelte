<script lang="ts">
	import { changed, question, unsaved } from '#lib/state/unsaved.svelte.ts';
	import MachinePictureField from '#lib/components/MachinePictureField.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import ToolNozzles from '#lib/components/ToolNozzles.svelte';
	import PrinterCard from '#lib/components/printer/PrinterCard.svelte';
	import { suggestions } from '#lib/drawings/catalog.ts';
	import { clickOff } from '#lib/util/clickOff.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewPrinter, Printer, PrinterConnection, ToolNozzle } from '#lib/api/types.ts';
	import { tick } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		printers = $bindable(),
		selected = $bindable(''),
		itemCounts = {},
		fitted = {},
		nozzleFrom = {},
		connections = [],
		maintenanceDue = {},
		ondetails,
		onchange
	}: {
		printers: Printer[];
		/** The printer whose items are shown, or '' for all. */
		selected?: string;
		/** Equipment and accessories per printer id. */
		itemCounts?: Record<string, number>;
		/** What is on each printer now (nozzle, plate), by printer id. */
		fitted?: Record<string, string[]>;
		/** The installed nozzle item that sets a printer's nozzle fields, by printer id. */
		nozzleFrom?: Record<string, string>;
		/** The printers' connections, for what each one reports. */
		connections?: PrinterConnection[];
		/** How many maintenance tasks are due, by printer id. */
		maintenanceDue?: Record<string, number>;
		/** Opens a printer's details, by its id. */
		ondetails?: (id: string) => void;
		/** After a printer is renamed or deleted, so items can show the change. */
		onchange?: () => void;
	} = $props();

	const empty = (): NewPrinter => ({
		name: '',
		model: '',
		nozzle_diameter_mm: 0.4,
		is_default: false,
		notes: '',
		hardened_nozzle: false,
		power_w: null,
		filament_slots: null,
		build_x_mm: null,
		build_y_mm: null,
		build_z_mm: null
	});
	// null: no form; 'new': adding; otherwise the id being edited. The form
	// opens in a pop-up, so the list stays where it was.
	let editingId = $state<string | null>(null);
	const editing = $derived(printers.find((x) => x.id === editingId) ?? null);
	let nameInput = $state<HTMLInputElement>();
	let form = $state<NewPrinter>(empty());
	/** The nozzles of the tools after the first, while editing. */
	let nozzles = $state<ToolNozzle[]>([]);
	let confirmId = $state<string | null>(null);
	let busy = $state(false);
	/** The installed nozzle item that decides Hardened nozzle for the printer being edited. */
	const setBy = $derived(editingId && editingId !== 'new' ? nozzleFrom[editingId] : undefined);
	let error = $state<string | null>(null);
	// The printer form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	const dirty = () => editingId !== null && changed({ form, nozzles }, opened);
	unsaved(dirty, 'the printer');

	/** Whether to close: yes with nothing to lose, else what the person says. */
	function okToClose() {
		return !dirty() || confirm(question(['the printer'])!);
	}

	function startAdd() {
		form = empty();
		form.is_default = printers.length === 0;
		nozzles = [];
		editingId = 'new';
		error = null;
		opened = $state.snapshot({ form, nozzles });
		tick().then(() => nameInput?.focus());
	}

	function startEdit(p: Printer) {
		form = { ...p, model: p.model ?? '', notes: p.notes ?? '' };
		nozzles = (p.extra_nozzles ?? []).map((n) => ({ ...n }));
		editingId = p.id;
		error = null;
		opened = $state.snapshot({ form, nozzles });
	}

	/** All three sides of the build volume, or none of them. */
	function buildVolume() {
		const sides = [form.build_x_mm, form.build_y_mm, form.build_z_mm].map((v) =>
			Number(v) > 0 ? Math.round(Number(v)) : null
		);
		const [x, y, z] = sides.every((v) => v != null) ? sides : [null, null, null];
		return { build_x_mm: x, build_y_mm: y, build_z_mm: z };
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		const body: NewPrinter = {
			name: form.name.trim(),
			model: form.model?.trim() || null,
			nozzle_diameter_mm: Number(form.nozzle_diameter_mm) || 0.4,
			is_default: form.is_default,
			notes: form.notes?.trim() || null,
			hardened_nozzle: form.hardened_nozzle,
			power_w: Number(form.power_w) > 0 ? Math.round(Number(form.power_w)) : null,
			filament_slots:
				Number(form.filament_slots) > 0
					? Math.min(32, Math.round(Number(form.filament_slots)))
					: null,
			...buildVolume(),
			extra_nozzles: nozzles
				.map((n) => ({ tool: n.tool, diameter_mm: Number(n.diameter_mm) }))
				.filter((n) => n.diameter_mm > 0)
		};
		try {
			const added = editingId === 'new' ? await api.createPrinter(body) : null;
			if (editingId && editingId !== 'new') await api.updatePrinter(editingId, body);
			// Reload: a new default clears the flag on the others.
			printers = await api.printers();
			// Show the new printer, so it can be connected right away.
			if (added) selected = added.id;
			if (editingId !== 'new') onchange?.();
			editingId = null;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 409
					? `There's already a printer called "${body.name}".`
					: err instanceof ApiError
						? err.message
						: 'Could not save the printer.';
		} finally {
			busy = false;
		}
	}

	/** Reads the printers again after a picture changes, so the cards show it. */
	async function reloadPictures() {
		try {
			printers = await api.printers();
		} catch {
			// The card shows the change once the page loads again.
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deletePrinter(id);
			printers = printers.filter((p) => p.id !== id);
			if (selected === id) selected = '';
			onchange?.();
			confirmId = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the printer.';
		} finally {
			busy = false;
		}
	}

	/** The printer's connection, while it is on. */
	const liveOf = (id: string) => connections.find((c) => c.printer_id === id && c.enabled) ?? null;

	// A click beside the cards shows every printer again. The printer's own
	// panel is below, outside this box; "Not tied to a printer" stays.
	let grid = $state<HTMLUListElement>();
	const away = clickOff(
		() => ({ grid }),
		() => {
			if (printers.some((p) => p.id === selected)) selected = '';
		}
	);
</script>

<svelte:window onpointerdowncapture={away.pressed} onclick={away.clicked} />

<div class="mb-1 flex flex-wrap items-center justify-between gap-2">
	<h2 class="text-lg font-semibold">Printers</h2>
	<button type="button" data-write class="btn-add pointer-coarse:min-h-11" onclick={startAdd}>
		+ Add printer
	</button>
</div>
<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">
	Select a printer to see its equipment and to connect it, so Rollcall logs its prints.
</p>

{#if printers.length === 0}
	<p class="py-2 text-sm text-slate-500 dark:text-slate-400">No printers yet.</p>
{/if}
<ul bind:this={grid} class="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
	{#if printers.length > 0}
		<li class="text-sm">
			<button
				type="button"
				class="flex h-full w-full flex-col justify-center rounded-2xl p-4 text-left transition pointer-coarse:min-h-11 {selected ===
				''
					? 'bg-accent-50 ring-2 ring-accent-500 dark:bg-accent-950/40 dark:ring-accent-500'
					: 'ring-1 ring-line hover:bg-slate-50 dark:hover:bg-slate-800/60'}"
				aria-pressed={selected === ''}
				onclick={() => (selected = '')}
			>
				<p class="text-base font-semibold">All printers</p>
				<p class="text-xs text-slate-600 dark:text-slate-400">
					Every item, for any printer or none
				</p>
			</button>
		</li>
	{/if}
	{#each printers as p (p.id)}
		<li class="min-w-0">
			<PrinterCard
				printer={p}
				live={liveOf(p.id)?.live ?? null}
				kind={liveOf(p.id)?.kind ?? null}
				selected={selected === p.id}
				itemCount={itemCounts[p.id] ?? 0}
				fitted={fitted[p.id] ?? []}
				maintenanceDue={maintenanceDue[p.id] ?? 0}
				confirming={confirmId === p.id}
				{busy}
				onselect={() => (selected = selected === p.id ? '' : p.id)}
				ondetails={ondetails ? () => ondetails(p.id) : undefined}
				onedit={() => startEdit(p)}
				ondelete={() => (confirmId = p.id)}
				onconfirm={() => remove(p.id)}
				oncancel={() => (confirmId = null)}
			/>
		</li>
	{/each}
</ul>
{#if error && editingId === null}<p
		class="mt-2 text-sm text-red-600 dark:text-red-400"
		role="alert"
	>
		{error}
	</p>{/if}

<Modal
	open={editingId !== null}
	title={editing ? `Edit ${editing.name}` : 'New printer'}
	width="2xl"
	canClose={okToClose}
	onclose={() => (editingId = null)}
>
	<form onsubmit={save} class="grid grid-cols-2 gap-3">
		<MachinePictureField
			kind="printer"
			id={editingId === 'new' ? null : editingId}
			model={form.model}
			name={form.name}
			photoUrl={editing?.photo_url ?? null}
			onchange={reloadPictures}
		/>
		<label>
			<span class="field-label">Name *</span>
			<input
				type="text"
				bind:this={nameInput}
				bind:value={form.name}
				placeholder="X1C"
				class="field w-full mt-1"
				required
			/>
		</label>
		<label>
			<span class="field-label">Model</span>
			<input
				type="text"
				bind:value={form.model}
				placeholder="Bambu Lab X1 Carbon"
				class="field w-full mt-1"
				list="{uid}-printer-models"
			/>
			<datalist id="{uid}-printer-models">
				{#each suggestions('printer') as m (m)}<option value={m}></option>{/each}
			</datalist>
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-printer-nozzle" class="field-label">
					{nozzles.length > 0 ? 'Nozzle of tool T0 (mm)' : 'Nozzle (mm)'}
				</label>
				<Help id="printer.nozzle" label="Nozzle" />
			</span>
			<input
				id="{uid}-printer-nozzle"
				type="number"
				inputmode="decimal"
				step="0.05"
				min="0.1"
				bind:value={form.nozzle_diameter_mm}
				class="field w-full mt-1"
			/>
		</div>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-printer-power" class="field-label">Power while printing (W)</label>
				<Help id="printer.power" label="Power while printing" />
			</span>
			<input
				id="{uid}-printer-power"
				type="number"
				inputmode="numeric"
				step="1"
				min="1"
				bind:value={form.power_w}
				placeholder="Bambu X1C: about 200"
				class="field w-full mt-1"
			/>
		</div>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-printer-slots" class="field-label">Filament slots</label>
				<Help id="printer.slots" label="Filament slots" />
			</span>
			<input
				id="{uid}-printer-slots"
				type="number"
				inputmode="numeric"
				step="1"
				min="1"
				max="32"
				bind:value={form.filament_slots}
				placeholder="4 with an AMS or MMU"
				class="field w-full mt-1"
			/>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				For loading spools by hand. A connected printer reports its own.
			</span>
		</div>
		<fieldset aria-labelledby="{uid}-printer-buildVolume" class="col-span-2">
			<legend class="field-label">
				<span class="inline-flex items-center gap-1">
					<span id="{uid}-printer-buildVolume">Build volume (mm)</span>
					<Help id="printer.buildVolume" label="Build volume" />
				</span>
			</legend>
			<div class="mt-1 grid grid-cols-3 gap-2">
				{#each [['build_x_mm', 'Width'], ['build_y_mm', 'Depth'], ['build_z_mm', 'Height']] as const as [key, label] (key)}
					<label>
						<span class="sr-only">{label}</span>
						<input
							type="number"
							inputmode="numeric"
							step="1"
							min="1"
							max="10000"
							bind:value={form[key]}
							placeholder={label}
							aria-label="Build {label.toLowerCase()} in mm"
							class="field w-full"
						/>
					</label>
				{/each}
			</div>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				A model's page says which printers it fits. Bambu Lab P1S, X1 and A1: 256 each.
			</span>
		</fieldset>
		<label class="col-span-2 flex items-center gap-2 text-sm">
			<input type="checkbox" bind:checked={form.is_default} class="size-4 accent-accent-600" />
			Default printer
		</label>
		<ToolNozzles bind:nozzles />
		<label class="col-span-2 flex items-center gap-2 text-sm">
			<input
				type="checkbox"
				bind:checked={form.hardened_nozzle}
				disabled={!!setBy}
				class="size-4 accent-accent-600"
			/>
			Hardened nozzle (fit for abrasive filament like CF or GF)
		</label>
		{#if setBy}
			<p class="col-span-2 -mt-2 text-xs text-slate-600 dark:text-slate-400">
				Set by <b>{setBy}</b>, which is on this printer. Change it on that item.
			</p>
		{/if}
		<label class="col-span-2">
			<span class="field-label">Notes</span>
			<input type="text" bind:value={form.notes} class="field w-full mt-1" />
		</label>
		{#if error}
			<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
		{/if}
		<div class="col-span-2 flex justify-end gap-2">
			<button
				type="button"
				onclick={() => {
					if (okToClose()) editingId = null;
				}}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={busy} class="btn-primary">
				{editingId === 'new' ? 'Add' : 'Save'}
			</button>
		</div>
	</form>
</Modal>
