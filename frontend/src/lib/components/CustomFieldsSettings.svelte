<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { CustomField, FieldKind } from '#lib/api/types.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let fields = $state<CustomField[]>([]);
	let loaded = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	// The new field's form, or one being edited (by id).
	let adding = $state(false);
	let editId = $state<string | null>(null);
	let removeId = $state<string | null>(null);
	let form = $state({ name: '', kind: 'text' as FieldKind, choices: '', sort_order: 0 });
	// The form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => (adding || editId !== null) && changed(form, opened), 'the custom field');

	const KINDS: { value: FieldKind; label: string }[] = [
		{ value: 'text', label: 'Text' },
		{ value: 'number', label: 'Number' },
		{ value: 'boolean', label: 'Yes or no' },
		{ value: 'choice', label: 'A list of choices' },
		{ value: 'date', label: 'Date' }
	];
	const kindLabel = (k: FieldKind) => KINDS.find((x) => x.value === k)?.label ?? k;
	const sorted = (list: CustomField[]) =>
		[...list].sort(
			(a, b) =>
				a.sort_order - b.sort_order || a.name.toLowerCase().localeCompare(b.name.toLowerCase())
		);

	onMount(async () => {
		try {
			fields = await api.customFields();
			loaded = true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the custom fields.';
		}
	});

	function startAdd() {
		form = { name: '', kind: 'text', choices: '', sort_order: fields.length };
		editId = null;
		adding = true;
		opened = $state.snapshot(form);
		error = null;
	}

	function startEdit(f: CustomField) {
		form = { name: f.name, kind: f.kind, choices: f.choices.join('\n'), sort_order: f.sort_order };
		adding = false;
		editId = f.id;
		opened = $state.snapshot(form);
		error = null;
	}

	async function run(action: () => Promise<void>, fallback: string) {
		busy = true;
		error = null;
		try {
			await action();
		} catch (e) {
			error = e instanceof ApiError ? e.message : fallback;
		} finally {
			busy = false;
		}
	}

	const choices = () =>
		form.choices
			.split('\n')
			.map((c) => c.trim())
			.filter(Boolean);

	const save = (e: SubmitEvent) => {
		e.preventDefault();
		return run(async () => {
			if (editId) {
				const f = await api.updateCustomField(editId, {
					name: form.name,
					choices: choices(),
					sort_order: Number(form.sort_order) || 0
				});
				fields = sorted(fields.map((x) => (x.id === f.id ? f : x)));
				editId = null;
			} else {
				const f = await api.createCustomField({
					name: form.name,
					kind: form.kind,
					choices: choices(),
					sort_order: Number(form.sort_order) || 0
				});
				fields = sorted([...fields, f]);
				adding = false;
			}
		}, 'Could not save the field.');
	};

	const remove = (f: CustomField) =>
		run(async () => {
			await api.deleteCustomField(f.id);
			fields = fields.filter((x) => x.id !== f.id);
			removeId = null;
		}, 'Could not delete the field.');
</script>

{#snippet editor()}
	<form
		onsubmit={save}
		class="mt-3 grid gap-3 rounded-xl bg-slate-50 p-3 sm:grid-cols-[1fr_12rem_6rem] dark:bg-slate-800/50"
	>
		<label>
			<span class="field-label">Name</span>
			<input type="text" bind:value={form.name} required maxlength="60" class="field mt-1 w-full" />
		</label>
		<label>
			<span class="field-label">Type</span>
			<select bind:value={form.kind} disabled={!!editId} class="field mt-1 w-full">
				{#each KINDS as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
			</select>
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-customFields-order" class="field-label">Order</label>
				<Help id="customFields.order" label="Order" />
			</span>
			<input
				id="{uid}-customFields-order"
				type="number"
				inputmode="numeric"
				step="1"
				bind:value={form.sort_order}
				class="field mt-1 w-full"
			/>
		</div>
		{#if form.kind === 'choice'}
			<label class="sm:col-span-3">
				<span class="field-label">Choices, one per line</span>
				<textarea bind:value={form.choices} rows="4" required class="field mt-1 w-full"></textarea>
			</label>
		{/if}
		<span class="flex gap-2 sm:col-span-3">
			<button type="submit" disabled={busy} class="btn-primary px-3 py-1.5">
				{editId ? 'Save' : 'Add'}
			</button>
			<button
				type="button"
				class="btn-outline"
				onclick={() => {
					adding = false;
					editId = null;
				}}
			>
				Cancel
			</button>
		</span>
	</form>
{/snippet}

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Custom fields</h2>
	{#if loaded && !adding}
		<button type="button" class="btn-add" onclick={startAdd}>+ Add field</button>
	{/if}
</div>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Your own fields on every spool, such as the dryer you use or a shop note. Fill them in on a
	spool's page, and filter the spool list by them. People you share a location with see your fields
	on your spools.
</p>

{#if adding}{@render editor()}{/if}

{#if loaded}
	{#if fields.length}
		<ul class="mt-3 divide-y divide-slate-200 text-sm dark:divide-slate-800">
			{#each fields as f (f.id)}
				<li class="py-2">
					{#if editId === f.id}
						{@render editor()}
					{:else}
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="min-w-0">
								<span class="font-medium">{f.name}</span>
								<span class="text-xs text-slate-500 dark:text-slate-400">
									· {kindLabel(f.kind)}{f.kind === 'choice' ? `: ${f.choices.join(', ')}` : ''}
								</span>
							</div>
							{#if removeId === f.id}
								<span class="flex flex-wrap items-center gap-2">
									<span class="text-xs">Delete {f.name} and its values on every spool?</span>
									<button
										type="button"
										disabled={busy}
										class="rounded-lg bg-red-600 px-3 py-1.5 text-sm font-medium text-white"
										onclick={() => remove(f)}
									>
										Delete
									</button>
									<button type="button" class="btn-outline" onclick={() => (removeId = null)}>
										Keep
									</button>
								</span>
							{:else}
								<span class="flex gap-2">
									<button type="button" class="btn-outline" onclick={() => startEdit(f)}>
										Edit
									</button>
									<button type="button" class="btn-outline" onclick={() => (removeId = f.id)}>
										Delete
									</button>
								</span>
							{/if}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{:else if !adding}
		<p class="mt-3 text-sm text-slate-500 dark:text-slate-400">No custom fields yet.</p>
	{/if}
{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
