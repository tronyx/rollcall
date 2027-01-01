<script lang="ts">
	// Your filament dryers, built like the printers list: add, edit and delete
	// them, and pick one to see what's drying in each of its slots.
	import { changed, question, unsaved } from '#lib/state/unsaved.svelte.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { clickOff } from '#lib/util/clickOff.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import DryingDialog from '#lib/components/DryingDialog.svelte';
	import MachinePicture from '#lib/components/MachinePicture.svelte';
	import MachinePictureField from '#lib/components/MachinePictureField.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import { suggestions } from '#lib/drawings/catalog.ts';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Dryer, NewDryer, Spool } from '#lib/api/types.ts';
	import { inUseLine, timeLeft } from '#lib/util/dryers.ts';
	import { serverNow, useServerClock } from '#lib/state/serverClock.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import { onMount, tick } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		dryers = $bindable(),
		selected = $bindable(''),
		spools,
		onchange
	}: {
		dryers: Dryer[];
		/** The dryer whose slots are shown, or '' for none. */
		selected?: string;
		/** For picking what goes in an empty slot, and the colors of what's in one. */
		spools: Spool[];
		/** After spools go in or come out, so the page can show their new status. */
		onchange?: () => void;
	} = $props();

	const empty = (): NewDryer => ({ name: '', model: '', slots: 1, notes: '' });
	// null: no form; 'new': adding; otherwise the id being edited. The form
	// opens in a pop-up, so the list stays where it was.
	let editingId = $state<string | null>(null);
	const editing = $derived(dryers.find((x) => x.id === editingId) ?? null);
	let nameInput = $state<HTMLInputElement>();
	let form = $state<NewDryer>(empty());
	let confirmId = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	// The dryer form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	const dirty = () => editingId !== null && changed(form, opened);
	unsaved(dirty, 'the dryer');

	/** Whether to close: yes with nothing to lose, else what the person says. */
	function okToClose() {
		return !dirty() || confirm(question(['the dryer'])!);
	}

	// One clock for every countdown in the list: the server's, so a device
	// whose own clock is off still counts right.
	// It asks the server only while something is drying.
	let now = $state(serverNow());
	onMount(() => {
		const timer = setInterval(() => (now = serverNow()), 1000);
		return () => clearInterval(timer);
	});
	const anyDrying = $derived(dryers.some((d) => d.drying.length > 0));
	$effect(() => {
		if (!anyDrying) return;
		return useServerClock(() => (now = serverNow()));
	});

	const shown = $derived(dryers.find((d) => d.id === selected) ?? null);
	/** The slots of the shown dryer, 1 up, with what's drying in each. */
	const slotRows = $derived(
		shown
			? Array.from({ length: shown.slots }, (_, i) => ({
					slot: i + 1,
					session: shown.drying.find((s) => s.slot === i + 1) ?? null
				}))
			: []
	);
	const byId = $derived(new Map(spools.map((s) => [s.id, s])));
	// Spools that can go in: not already drying, used up or put away.
	const dryable = $derived(spools.filter((s) => s.status === 'active' || s.status === 'sealed'));

	// The empty slot a spool is being picked for, then the spool going in it.
	let picking = $state<number | null>(null);
	let going = $state<{ id: string; name: string } | null>(null);
	let dialog = $state(false);

	function startAdd() {
		form = empty();
		editingId = 'new';
		error = null;
		opened = $state.snapshot(form);
		tick().then(() => nameInput?.focus());
	}

	function startEdit(d: Dryer) {
		form = { name: d.name, model: d.model ?? '', slots: d.slots, notes: d.notes ?? '' };
		editingId = d.id;
		error = null;
		opened = $state.snapshot(form);
	}

	async function reload() {
		try {
			dryers = await api.dryers();
		} catch {
			// The list shows the change once the page loads again.
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		const body: NewDryer = {
			name: form.name.trim(),
			model: form.model?.trim() || null,
			slots: Math.min(32, Math.max(1, Math.round(Number(form.slots) || 1))),
			notes: form.notes?.trim() || null
		};
		try {
			const added = editingId === 'new' ? await api.createDryer(body) : null;
			if (editingId && editingId !== 'new') await api.updateDryer(editingId, body);
			dryers = await api.dryers();
			// Show the new dryer, so a spool can go in right away.
			if (added) selected = added.id;
			editingId = null;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 409 && err.message === 'That already exists.'
					? `There's already a dryer called "${body.name}".`
					: err instanceof ApiError
						? err.message
						: 'Could not save the dryer.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteDryer(id);
			dryers = dryers.filter((d) => d.id !== id);
			if (selected === id) selected = '';
			confirmId = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the dryer.';
		} finally {
			busy = false;
		}
	}

	async function endNow(sessionId: string) {
		busy = true;
		error = null;
		try {
			await api.endDrying(sessionId);
			await reload();
			onchange?.();
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't end the drying.";
		} finally {
			busy = false;
		}
	}

	function picked(id: string | null) {
		const s = id ? byId.get(id) : null;
		if (!s) return;
		going = { id: s.id, name: spoolLabel(s) };
		dialog = true;
	}

	let grid = $state<HTMLUListElement>();
	let panel = $state<HTMLDivElement>();

	// A click beside the cards puts the dryer away.
	const away = clickOff(
		() => ({ grid, panel }),
		() => {
			if (!selected) return;
			selected = '';
			picking = null;
		}
	);

	async function started() {
		picking = null;
		going = null;
		await reload();
		onchange?.();
	}
</script>

<svelte:window onpointerdowncapture={away.pressed} onclick={away.clicked} />

<div class="mb-1 flex flex-wrap items-center justify-between gap-2">
	<h2 class="text-lg font-semibold">Dryers</h2>
	<button type="button" data-write class="btn-add pointer-coarse:min-h-11" onclick={startAdd}>
		+ Add dryer
	</button>
</div>
<p class="mb-3 text-sm text-slate-500 dark:text-slate-400">
	Select a dryer to see what's drying in each slot, and to put a spool in.
</p>

{#if dryers.length === 0}
	<p class="py-2 text-sm text-slate-500 dark:text-slate-400">No dryers yet.</p>
{/if}
<ul bind:this={grid} class="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
	{#each dryers as d (d.id)}
		<li class="min-w-0">
			<div
				class="flex h-full flex-col rounded-2xl bg-card text-sm shadow-sm transition motion-safe:hover:-translate-y-0.5 hover:shadow-md {selected ===
				d.id
					? 'ring-2 ring-accent-500'
					: 'ring-1 ring-line'}"
			>
				<button
					type="button"
					class="@container flex min-w-0 flex-1 flex-col rounded-t-2xl p-4 text-left {selected ===
					d.id
						? 'bg-accent-50 dark:bg-accent-950/40'
						: 'hover:bg-slate-50 dark:hover:bg-slate-800/60'}"
					aria-pressed={selected === d.id}
					onclick={() => {
						selected = selected === d.id ? '' : d.id;
						picking = null;
					}}
				>
					<span class="block">
						<!-- At the top right, the text flowing around it; it grows with the card. -->
						<span class="float-right mb-2 ml-3">
							<MachinePicture
								kind="dryer"
								model={d.model}
								name={d.name}
								photoUrl={d.photo_url}
								size={112}
								sizeClass="size-20 @xs:size-24 @sm:size-28"
								decorative
							/>
						</span>
						<span class="flex items-start gap-3">
							<span class="min-w-0 flex-1">
								<span class="block truncate text-lg leading-snug font-semibold">{d.name}</span>
								{#if d.model}
									<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
										{d.model}
									</span>
								{/if}
							</span>
						</span>
						<span class="mt-2 block text-xs text-slate-600 dark:text-slate-400">
							{inUseLine(d)}{d.notes ? ` · ${d.notes}` : ''}
						</span>
						{#if d.drying.length}
							<!-- What's in it, as the printer cards list what's loaded. -->
							<span class="mt-3 block">
								<span class="stat-label">Drying:</span>
								<span class="mt-1 flex flex-wrap gap-1.5">
									{#each [...d.drying].sort((a, b) => (a.slot ?? 0) - (b.slot ?? 0)) as run (run.id)}
										<span
											data-drying
											class="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full bg-slate-100 py-0.5 pr-2 pl-1 text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-200"
										>
											<ColorSwatch of={run} size="xs" />
											<span class="truncate">{run.spool_name}</span>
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
					{#if confirmId === d.id}
						<ConfirmInline
							message="Delete {d.name}? Its past drying keeps its name."
							{busy}
							onconfirm={() => remove(d.id)}
							oncancel={() => (confirmId = null)}
						/>
					{:else}
						<button
							type="button"
							data-write
							class="link-action rounded px-3 py-2 pointer-coarse:min-h-11"
							aria-label="Edit {d.name}"
							onclick={() => startEdit(d)}
						>
							Edit
						</button>
						<button
							type="button"
							data-write
							class="rounded px-3 py-2 text-sm text-slate-600 hover:text-red-600 pointer-coarse:min-h-11 dark:text-slate-400 dark:hover:text-red-400"
							aria-label="Delete {d.name}"
							onclick={() => (confirmId = d.id)}
						>
							Delete
						</button>
					{/if}
				</div>
			</div>
		</li>
	{/each}
</ul>
{#if error && editingId === null}<p
		class="mt-2 text-sm text-red-600 dark:text-red-400"
		role="alert"
	>
		{error}
	</p>{/if}

{#if shown}
	<div
		bind:this={panel}
		class="@container mt-4 border-t border-slate-200 pt-4 dark:border-line-soft"
	>
		<!-- The drawing at the top right, as on the cards, with the slots full width below. -->
		<div class="mb-2 flex items-center justify-between gap-4">
			<h3 class="min-w-0 font-semibold">What's drying in {shown.name}</h3>
			<MachinePicture
				kind="dryer"
				model={shown.model}
				name={shown.name}
				photoUrl={shown.photo_url}
				size={112}
				sizeClass="size-20 @sm:size-24 @xl:size-28"
			/>
		</div>
		<ul class="divide-y divide-slate-100 dark:divide-line-soft">
			{#each slotRows as { slot, session } (slot)}
				<li class="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-sm">
					<span class="w-14 shrink-0 text-xs text-slate-500 dark:text-slate-400">Slot {slot}</span>
					{#if session}
						<ColorSwatch of={session} size="sm" />
						<span class="min-w-0 flex-1">
							<a
								href={resolve('/spools/[id]', { id: session.spool_id })}
								class="block truncate font-medium hover:underline"
							>
								{session.spool_name}
							</a>
							<span class="block text-xs text-slate-600 dark:text-slate-400">
								{session.temperature_c != null ? `${session.temperature_c}°C · ` : ''}{timeLeft(
									session.ends_at,
									now
								)}
							</span>
						</span>
						<button
							type="button"
							data-write
							disabled={busy}
							class="link-action rounded px-3 py-2 pointer-coarse:min-h-11"
							aria-label="End now: {session.spool_name}"
							onclick={() => endNow(session.id)}
						>
							End now
						</button>
					{:else if picking === slot}
						<SpoolPicker
							spools={dryable}
							value={null}
							onpick={picked}
							label="Spool for slot {slot}"
							class="min-w-0 flex-1"
						/>
						<button
							type="button"
							class="rounded px-3 py-2 text-sm text-slate-600 pointer-coarse:min-h-11 dark:text-slate-400"
							onclick={() => (picking = null)}
						>
							Cancel
						</button>
					{:else}
						<span class="flex-1 text-slate-500 dark:text-slate-400">Empty</span>
						<button
							type="button"
							data-write
							class="link-action rounded px-3 py-2 pointer-coarse:min-h-11"
							aria-label="Dry a spool here, in slot {slot}"
							onclick={() => (picking = slot)}
						>
							Dry a spool here
						</button>
					{/if}
				</li>
			{/each}
		</ul>
	</div>
{/if}

{#if going && shown && picking != null}
	<DryingDialog
		bind:open={dialog}
		spools={[going]}
		dryerId={shown.id}
		slot={picking}
		onstarted={started}
	/>
{/if}

<Modal
	open={editingId !== null}
	title={editing ? `Edit ${editing.name}` : 'New dryer'}
	width="2xl"
	canClose={okToClose}
	onclose={() => (editingId = null)}
>
	<form onsubmit={save} class="grid grid-cols-2 gap-3">
		<MachinePictureField
			kind="dryer"
			id={editingId === 'new' ? null : editingId}
			model={form.model}
			name={form.name}
			photoUrl={editing?.photo_url ?? null}
			onchange={reload}
		/>
		<label>
			<span class="field-label">Name *</span>
			<input
				type="text"
				bind:this={nameInput}
				bind:value={form.name}
				placeholder="Sunlu S4"
				class="field w-full mt-1"
				required
			/>
		</label>
		<label>
			<span class="field-label">Model</span>
			<input
				type="text"
				bind:value={form.model}
				placeholder="Sunlu FilaDryer S4"
				class="field w-full mt-1"
				list="{uid}-dryer-models"
			/>
			<datalist id="{uid}-dryer-models">
				{#each suggestions('dryer') as m (m)}<option value={m}></option>{/each}
			</datalist>
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-dryer-slots" class="field-label">Slots *</label>
				<Help id="dryer.slots" label="Slots" />
			</span>
			<input
				id="{uid}-dryer-slots"
				type="number"
				inputmode="numeric"
				step="1"
				min="1"
				max="32"
				bind:value={form.slots}
				class="field w-full mt-1"
				required
			/>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				How many spools it takes at once.
			</span>
		</div>
		<label>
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
