<script lang="ts">
	// Under a selected printer: its maintenance tasks, how far along each is,
	// Done to start one again, and the log of what was done.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { MaintenanceEntry, MaintenanceTask, Printer } from '#lib/api/types.ts';
	import { entryWords, everyWords, sinceWords } from '#lib/util/maintenance.ts';
	import { dayOf, fromLocalInput } from '#lib/util/format.ts';
	import ConfirmInline from './ConfirmInline.svelte';
	import Help from './Help.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount, untrack } from 'svelte';
	const uid = $props.id();

	let {
		printer,
		tasks,
		reload = 0,
		onchanged
	}: {
		printer: Printer;
		/** This printer's tasks. */
		tasks: MaintenanceTask[];
		/** Changes when something on the page may have logged an entry (a part's wear reset). */
		reload?: number;
		/** After a task is added, changed, done or deleted: the printer's tasks now. */
		onchanged: (tasks: MaintenanceTask[]) => void;
	} = $props();

	let log = $state<MaintenanceEntry[] | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	/** null: no form; 'new': adding; otherwise the task being edited. */
	let editing = $state<string | 'new' | null>(null);
	const blank = { name: '', hours: null as number | null, days: null as number | null, notes: '' };
	let form = $state({ ...blank });
	let opened = { ...blank };
	let confirmTask = $state<string | null>(null);

	let adding = $state(false);
	let note = $state('');
	let when = $state('');
	let confirmEntry = $state<string | null>(null);

	unsaved(
		() => (editing !== null && changed(form, opened)) || (adding && note.trim() !== ''),
		'the maintenance'
	);

	async function loadLog() {
		try {
			log = await api.maintenanceLog(printer.id);
		} catch {
			// The tasks still work without it.
			log = [];
		}
	}
	$effect(() => {
		void reload;
		untrack(loadLog);
	});
	// Done, an entry or a wear reset in another tab; log entries made under
	// a printer announce `printers`.
	onMount(() => onLiveChange(['maintenance', 'equipment', 'printers'], loadLog));

	function failed(err: unknown, what: string) {
		error = err instanceof ApiError ? err.message : what;
	}

	function startAdd() {
		form = { ...blank };
		opened = { ...blank };
		editing = 'new';
		error = null;
	}

	function startEdit(t: MaintenanceTask) {
		form = { name: t.name, hours: t.every_hours, days: t.every_days, notes: t.notes ?? '' };
		opened = { ...form };
		editing = t.id;
		error = null;
	}

	const num = (v: number | null) =>
		v == null || String(v).trim() === '' ? null : Math.round(Number(v));

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		const body = {
			name: form.name.trim(),
			every_hours: num(form.hours),
			every_days: num(form.days),
			notes: form.notes.trim() || null
		};
		try {
			const saved =
				editing === 'new'
					? await api.createMaintenanceTask(printer.id, body)
					: await api.updateMaintenanceTask(printer.id, editing!, body);
			onchanged(
				tasks.some((t) => t.id === saved.id)
					? tasks.map((t) => (t.id === saved.id ? saved : t))
					: [...tasks, saved]
			);
			editing = null;
		} catch (err) {
			failed(err, "Couldn't save the task.");
		} finally {
			busy = false;
		}
	}

	async function done(t: MaintenanceTask) {
		busy = true;
		error = null;
		try {
			const saved = await api.maintenanceDone(t.id);
			onchanged(tasks.map((x) => (x.id === saved.id ? saved : x)));
			await loadLog();
		} catch (err) {
			failed(err, "Couldn't mark it done.");
		} finally {
			busy = false;
		}
	}

	async function removeTask(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteMaintenanceTask(printer.id, id);
			onchanged(tasks.filter((t) => t.id !== id));
			confirmTask = null;
			// Its entries keep its name in their note.
			await loadLog();
		} catch (err) {
			failed(err, "Couldn't delete the task.");
		} finally {
			busy = false;
		}
	}

	async function addEntry(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await api.addMaintenanceEntry(printer.id, {
				note: note.trim(),
				...(when ? { done_at: fromLocalInput(when) } : {})
			});
			await loadLog();
			adding = false;
			note = '';
			when = '';
		} catch (err) {
			failed(err, "Couldn't add the entry.");
		} finally {
			busy = false;
		}
	}

	async function removeEntry(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteMaintenanceEntry(printer.id, id);
			log = (log ?? []).filter((x) => x.id !== id);
			confirmEntry = null;
			// A task it was for counts from the entry before it again.
			onchanged(
				await api.maintenanceTasks().then((all) => all.filter((t) => t.printer_id === printer.id))
			);
		} catch (err) {
			failed(err, "Couldn't delete the entry.");
		} finally {
			busy = false;
		}
	}

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#snippet taskForm()}
	<form onsubmit={save} class="mt-2 grid grid-cols-2 gap-3 rounded-xl p-3 ring-1 ring-line">
		<label class="col-span-2">
			<span class="field-label">Task *</span>
			<input
				type="text"
				bind:value={form.name}
				placeholder="Lubricate the Z rods"
				maxlength="200"
				class="field mt-1 w-full"
				required
			/>
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-hours" class="field-label">Every (print hours)</label>
				<Help id="maintenance.hours" label="Every, in print hours" />
			</span>
			<input
				id="{uid}-hours"
				type="number"
				inputmode="numeric"
				min="1"
				step="1"
				placeholder="200"
				bind:value={form.hours}
				class="field mt-1 w-full"
			/>
		</div>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-days" class="field-label">Every (days)</label>
				<Help id="maintenance.days" label="Every, in days" />
			</span>
			<input
				id="{uid}-days"
				type="number"
				inputmode="numeric"
				min="1"
				step="1"
				placeholder="90"
				bind:value={form.days}
				class="field mt-1 w-full"
			/>
		</div>
		<label class="col-span-2">
			<span class="field-label">Notes</span>
			<input type="text" bind:value={form.notes} class="field mt-1 w-full" />
		</label>
		<p class="col-span-2 {hint}">Set hours, days or both. It's due at whichever comes first.</p>
		<div class="col-span-2 flex justify-end gap-2">
			<button
				type="button"
				onclick={() => (editing = null)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={busy} class="btn-primary">
				{editing === 'new' ? 'Add task' : 'Save'}
			</button>
		</div>
	</form>
{/snippet}

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="text-lg font-semibold">Maintenance</h2>
	{#if editing !== 'new'}
		<button type="button" data-write class="btn-add pointer-coarse:min-h-11" onclick={startAdd}>
			+ Add task
		</button>
	{/if}
</div>
<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
	Jobs that come round on {printer.name}, every so many print hours or days.
</p>

{#if editing === 'new'}{@render taskForm()}{/if}

{#if tasks.length === 0 && editing !== 'new'}
	<p class="mt-2 text-sm text-slate-500 dark:text-slate-400">No tasks yet.</p>
{:else}
	<ul class="mt-2 divide-y divide-slate-100 dark:divide-line-soft">
		{#each tasks as t (t.id)}
			<li class="py-2">
				{#if editing === t.id}
					{@render taskForm()}
				{:else}
					<div class="flex flex-wrap items-center gap-x-3 gap-y-1">
						<span class="min-w-0 flex-1">
							<span class="flex flex-wrap items-center gap-2">
								<span class="font-medium">{t.name}</span>
								{#if t.due}
									<span
										class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-semibold text-amber-900 dark:bg-amber-950 dark:text-amber-100"
										title={t.due_reason ?? undefined}
									>
										Due
									</span>
								{:else if t.due_soon}
									<span
										class="rounded-full px-2 py-0.5 text-xs font-medium text-amber-800 ring-1 ring-amber-300 dark:text-amber-200 dark:ring-amber-800"
									>
										Due soon
									</span>
								{/if}
							</span>
							<span class="block text-sm text-slate-600 tabular-nums dark:text-slate-300">
								{everyWords(t)} · {sinceWords(t)}
							</span>
							{#if t.notes}<span class="block {hint}">{t.notes}</span>{/if}
						</span>
						{#if confirmTask === t.id}
							<ConfirmInline
								message="Delete {t.name}? Its log entries stay."
								{busy}
								onconfirm={() => removeTask(t.id)}
								oncancel={() => (confirmTask = null)}
							/>
						{:else}
							<span class="flex items-center gap-1">
								<button
									type="button"
									data-write
									disabled={busy}
									class="btn-outline px-3 py-1.5 text-sm font-semibold pointer-coarse:min-h-11"
									aria-label="Done: {t.name}"
									onclick={() => done(t)}
								>
									Done
								</button>
								<button
									type="button"
									data-write
									class="link-action rounded px-2 py-1.5 pointer-coarse:min-h-11"
									aria-label="Edit {t.name}"
									onclick={() => startEdit(t)}
								>
									Edit
								</button>
								<button
									type="button"
									data-write
									class="rounded px-2 py-1.5 text-sm text-slate-600 hover:text-red-600 pointer-coarse:min-h-11 dark:text-slate-400 dark:hover:text-red-400"
									aria-label="Delete {t.name}"
									onclick={() => (confirmTask = t.id)}
								>
									Delete
								</button>
							</span>
						{/if}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

<div class="mt-4 flex flex-wrap items-center justify-between gap-2">
	<h3 class="font-semibold">Log</h3>
	{#if !adding}
		<button
			type="button"
			data-write
			class="link-action rounded px-2 py-1.5 pointer-coarse:min-h-11"
			onclick={() => {
				adding = true;
				error = null;
			}}
		>
			+ Add entry
		</button>
	{/if}
</div>
{#if adding}
	<form onsubmit={addEntry} class="mt-2 grid grid-cols-2 gap-3 rounded-xl p-3 ring-1 ring-line">
		<label class="col-span-2 sm:col-span-1">
			<span class="field-label">What was done *</span>
			<input
				type="text"
				bind:value={note}
				placeholder="Replaced the belt"
				maxlength="2000"
				class="field mt-1 w-full"
				required
			/>
		</label>
		<label class="col-span-2 sm:col-span-1">
			<span class="field-label">When</span>
			<input type="datetime-local" bind:value={when} class="field mt-1 w-full" />
			<span class="mt-1 block {hint}">Empty for now.</span>
		</label>
		<div class="col-span-2 flex justify-end gap-2">
			<button
				type="button"
				onclick={() => {
					adding = false;
					note = '';
					when = '';
				}}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={busy} class="btn-primary">Add entry</button>
		</div>
	</form>
{/if}
{#if log === null}
	<p class="mt-1 {hint}">Loading the log…</p>
{:else if log.length === 0}
	<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
		Nothing logged yet. Done on a task, a part's wear reset, and entries you add show here.
	</p>
{:else}
	<ul class="mt-1 space-y-1 text-sm">
		{#each log as e (e.id)}
			{@const words = entryWords(e)}
			<li class="flex flex-wrap items-baseline gap-x-2">
				<span class="text-slate-500 tabular-nums dark:text-slate-400">{dayOf(e.done_at)}</span>
				<span class="min-w-0 flex-1">
					{words.title}{#if words.note}<span class={hint}> · {words.note}</span>{/if}
				</span>
				{#if confirmEntry === e.id}
					<ConfirmInline
						message="Delete this entry?"
						{busy}
						onconfirm={() => removeEntry(e.id)}
						oncancel={() => (confirmEntry = null)}
					/>
				{:else}
					<button
						type="button"
						data-write
						class="rounded px-2 text-xs text-slate-500 hover:text-red-600 pointer-coarse:min-h-11 dark:text-slate-400 dark:hover:text-red-400"
						aria-label="Delete the entry from {dayOf(e.done_at)}"
						onclick={() => (confirmEntry = e.id)}
					>
						Delete
					</button>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
