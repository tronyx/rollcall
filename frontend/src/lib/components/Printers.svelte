<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import MachinePicture from '#lib/components/MachinePicture.svelte';
	import MachinePictureField from '#lib/components/MachinePictureField.svelte';
	import ToolNozzles from '#lib/components/ToolNozzles.svelte';
	import { suggestions } from '#lib/drawings/catalog.ts';
	import { clickOff } from '#lib/util/clickOff.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewPrinter, Printer, ToolNozzle } from '#lib/api/types.ts';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		printers = $bindable(),
		selected = $bindable(''),
		itemCounts = {},
		fitted = {},
		nozzleFrom = {},
		linked = {},
		printing = {},
		maintenanceDue = {},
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
		/** Connected printers' link state, by printer id. */
		linked?: Record<string, string>;
		/** Connected printers that are printing now, with the percent done if known, by printer id. */
		printing?: Record<string, number | null>;
		/** How many maintenance tasks are due, by printer id. */
		maintenanceDue?: Record<string, number>;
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
	let editingId = $state<string | null>(null);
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
	unsaved(() => editingId !== null && changed({ form, nozzles }, opened), 'the printer');

	function startAdd() {
		form = empty();
		form.is_default = printers.length === 0;
		nozzles = [];
		editingId = 'new';
		error = null;
		opened = $state.snapshot({ form, nozzles });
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

	/** "0.4", or "0.4 + 0.6" on a printer with a nozzle for each tool. */
	/** The color of the dot by a printer's name: printing, connected, offline, connecting or not connected. */
	function dotOf(id: string) {
		if (id in printing) return 'bg-sky-500 ring-sky-200 dark:bg-sky-400 dark:ring-sky-900';
		const state = linked[id];
		if (state === 'online')
			return 'bg-emerald-500 ring-emerald-200 dark:bg-emerald-400 dark:ring-emerald-900';
		if (state === 'offline') return 'bg-red-500 ring-red-200 dark:bg-red-400 dark:ring-red-900';
		if (state) return 'bg-amber-500 ring-amber-200 dark:bg-amber-400 dark:ring-amber-900';
		return 'bg-slate-300 ring-slate-200 dark:bg-slate-600 dark:ring-line';
	}

	const nozzlesOf = (p: Printer) =>
		[p.nozzle_diameter_mm, ...(p.extra_nozzles ?? []).map((n) => n.diameter_mm)].join(' + ');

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

{#snippet editor()}
	<form onsubmit={save} class="grid grid-cols-2 gap-3 py-3">
		<MachinePictureField
			kind="printer"
			id={editingId === 'new' ? null : editingId}
			model={form.model}
			name={form.name}
			photoUrl={printers.find((p) => p.id === editingId)?.photo_url ?? null}
			onchange={reloadPictures}
		/>
		<label>
			<span class="field-label">Name *</span>
			<input
				type="text"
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
		<label class="mt-6 flex items-center gap-2 text-sm">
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
		<div class="col-span-2 flex justify-end gap-2">
			<button
				type="button"
				onclick={() => (editingId = null)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={busy} class="btn-primary">
				{editingId === 'new' ? 'Add' : 'Save'}
			</button>
		</div>
	</form>
{/snippet}

<div class="mb-1 flex flex-wrap items-center justify-between gap-2">
	<h2 class="text-lg font-semibold">Printers</h2>
	{#if editingId !== 'new'}
		<button type="button" class="btn-add pointer-coarse:min-h-11" onclick={startAdd}>
			+ Add printer
		</button>
	{/if}
</div>
<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">
	Select a printer to see its equipment and to connect it, so Rollcall logs its prints.
</p>

{#if editingId === 'new'}{@render editor()}{/if}

{#if printers.length === 0 && editingId !== 'new'}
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
		<li class={editingId === p.id ? 'col-span-full' : 'min-w-0'}>
			{#if editingId === p.id}
				{@render editor()}
			{:else}
				<div
					class="flex h-full flex-col rounded-2xl bg-card text-sm shadow-sm transition motion-safe:hover:-translate-y-0.5 hover:shadow-md {selected ===
					p.id
						? 'ring-2 ring-accent-500'
						: 'ring-1 ring-line'}"
				>
					<button
						type="button"
						class="@container flex min-w-0 flex-1 flex-col rounded-t-2xl p-4 text-left {selected ===
						p.id
							? 'bg-accent-50 dark:bg-accent-950/40'
							: 'hover:bg-slate-50 dark:hover:bg-slate-800/60'}"
						aria-pressed={selected === p.id}
						onclick={() => (selected = selected === p.id ? '' : p.id)}
					>
						<span class="block">
							<!-- At the top right, the text flowing around it; it grows with the card. -->
							<span class="float-right mb-2 ml-3">
								<MachinePicture
									kind="printer"
									model={p.model}
									name={p.name}
									photoUrl={p.photo_url}
									size={112}
									sizeClass="size-20 @xs:size-24 @sm:size-28"
									decorative
								/>
							</span>
							<span class="flex items-start gap-2.5">
								<span
									class="mt-2 size-2.5 shrink-0 rounded-full ring-4 {dotOf(p.id)}"
									aria-hidden="true"
								></span>
								<span class="min-w-0 flex-1">
									<span class="block truncate text-lg leading-snug font-semibold">{p.name}</span>
									{#if p.model}
										<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
											{p.model}
										</span>
									{/if}
								</span>
							</span>
							<span class="mt-2 flex flex-wrap gap-1.5">
								<span
									class="inline-block rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap {linked[
										p.id
									] === 'online'
										? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200'
										: linked[p.id]
											? 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-200'
											: 'text-slate-600 ring-1 ring-line-strong dark:text-slate-300'}"
								>
									{linked[p.id] === 'online'
										? 'connected'
										: linked[p.id] === 'offline'
											? 'offline'
											: linked[p.id]
												? 'connecting'
												: 'not connected'}
								</span>
								{#if p.id in printing}
									<span
										class="inline-block rounded-full bg-sky-100 px-2 py-0.5 text-xs font-medium whitespace-nowrap text-sky-800 dark:bg-sky-900/60 dark:text-sky-200"
									>
										printing{printing[p.id] != null ? ` ${printing[p.id]}%` : ''}
									</span>
								{/if}
								{#if maintenanceDue[p.id]}
									<span
										class="inline-block rounded-full bg-amber-100 px-2 py-0.5 text-xs font-semibold whitespace-nowrap text-amber-900 dark:bg-amber-950 dark:text-amber-100"
									>
										{maintenanceDue[p.id] === 1
											? '1 task due'
											: `${maintenanceDue[p.id]} tasks due`}
									</span>
								{/if}
								{#if p.is_default}
									<span
										class="inline-block rounded-full bg-accent-100 px-2 py-0.5 text-xs font-medium whitespace-nowrap text-accent-800 dark:bg-accent-900/60 dark:text-accent-200"
									>
										default
									</span>
								{/if}
							</span>
							<span class="mt-3 block text-xs text-slate-600 dark:text-slate-400">
								<span class="font-mono tabular-nums">{nozzlesOf(p)} mm</span>{p.hardened_nozzle
									? ' hardened'
									: ''}
								{p.extra_nozzles?.length ? 'nozzles' : 'nozzle'}{#if p.power_w}
									· <span class="font-mono tabular-nums">{p.power_w} W</span>{/if} ·
								<span class="whitespace-nowrap">
									<span class="font-mono tabular-nums">{itemCounts[p.id] ?? 0}</span>
									{(itemCounts[p.id] ?? 0) === 1 ? 'item' : 'items'}
								</span>{p.notes ? ` · ${p.notes}` : ''}
							</span>
							{#if fitted[p.id]?.length}
								<span class="mt-1 block text-xs text-slate-600 dark:text-slate-300">
									On it now: {fitted[p.id].join(', ')}
								</span>
							{/if}
							{#if p.loaded?.length}
								<span class="mt-3 block">
									<span class="stat-label">Loaded:</span>
									<span class="mt-1 flex flex-wrap gap-1.5">
										{#each p.loaded as l (l.slot)}
											<span
												class="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full bg-slate-100 py-0.5 pr-2 pl-1 text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-200"
											>
												{#if l.color_hex}<ColorSwatch hex={l.color_hex} size="xs" />{/if}
												<span class="truncate">{l.name}</span>
											</span>
										{/each}
									</span>
								</span>
							{/if}
						</span>
					</button>
					<div
						class="flex flex-wrap items-center justify-end gap-1 border-t border-slate-100 px-2 py-1 dark:border-line-soft"
					>
						{#if confirmId === p.id}
							<ConfirmInline
								message="Delete {p.name}? Its items stay, for any printer. Its tuned settings go."
								{busy}
								onconfirm={() => remove(p.id)}
								oncancel={() => (confirmId = null)}
							/>
						{:else}
							<button
								type="button"
								data-write
								class="link-action rounded px-3 py-2 pointer-coarse:min-h-11"
								aria-label="Edit {p.name}"
								onclick={() => startEdit(p)}
							>
								Edit
							</button>
							<button
								type="button"
								data-write
								class="rounded px-3 py-2 text-sm text-slate-600 hover:text-red-600 pointer-coarse:min-h-11 dark:text-slate-400 dark:hover:text-red-400"
								aria-label="Delete {p.name}"
								onclick={() => (confirmId = p.id)}
							>
								Delete
							</button>
						{/if}
					</div>
				</div>
			{/if}
		</li>
	{/each}
</ul>
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
