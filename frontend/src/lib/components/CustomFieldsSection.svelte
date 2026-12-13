<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { CustomValue, Spool } from '#lib/api/types.ts';
	import CustomFieldInput from './CustomFieldInput.svelte';

	let {
		spool = $bindable(),
		card,
		readonly = false
	}: { spool: Spool; card: string; readonly?: boolean } = $props();

	let editing = $state(false);
	let draft = $state<Record<string, string>>({});
	let saving = $state(false);
	let error = $state<string | null>(null);

	const fields = $derived(spool.custom ?? []);
	const filled = $derived(fields.filter((f) => f.value !== null));

	function show(f: CustomValue): string {
		if (f.kind === 'boolean') return f.value === 'true' ? 'Yes' : 'No';
		return f.value ?? '';
	}

	// The values as the form opened, to tell whether any changed.
	let opened: unknown = null;
	unsaved(() => editing && changed(draft, opened), 'the custom fields');

	function open() {
		draft = Object.fromEntries(fields.map((f) => [f.field_id, f.value ?? '']));
		opened = { ...draft };
		error = null;
		editing = true;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		error = null;
		try {
			const values = Object.fromEntries(
				Object.entries(draft).map(([id, v]) => [id, v.trim() === '' ? null : v])
			);
			spool = await api.setCustomValues(spool.id, values);
			editing = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save.';
		} finally {
			saving = false;
		}
	}
</script>

{#if fields.length || (!readonly && spool.access === 'owner')}
	<section class={card}>
		<div class="flex items-center justify-between gap-2">
			<h2 class="font-semibold">Custom fields</h2>
			{#if !readonly && !editing && fields.length}
				<button type="button" class="btn-outline" onclick={open}>Edit</button>
			{/if}
		</div>
		{#if !fields.length}
			<p class="mt-2 text-sm text-slate-500 dark:text-slate-400">
				Add your own fields, such as the dryer you use or where you bought it, in
				<a
					href={resolve('/settings') + '#custom-fields'}
					class="tap-pad font-medium text-orange-700 hover:underline dark:text-orange-400"
				>
					Settings
				</a>.
			</p>
		{:else if editing}
			<form onsubmit={save} class="mt-3 grid gap-3 sm:grid-cols-2">
				{#each fields as f (f.field_id)}
					<label class="block">
						<span class="field-label">
							{f.name}
						</span>
						<CustomFieldInput
							bind:value={draft[f.field_id]}
							kind={f.kind}
							choices={f.choices}
							label={f.name}
							class="field mt-1 w-full"
						/>
					</label>
				{/each}
				<div class="flex gap-2 sm:col-span-2">
					<button type="submit" disabled={saving} class="btn-primary">
						{saving ? 'Saving…' : 'Save'}
					</button>
					<button type="button" class="btn-outline" onclick={() => (editing = false)}>
						Cancel
					</button>
				</div>
				{#if error}<p class="text-sm text-red-600 dark:text-red-400 sm:col-span-2" role="alert">
						{error}
					</p>{/if}
			</form>
		{:else if filled.length}
			<dl class="mt-2 grid gap-x-4 gap-y-2 text-sm sm:grid-cols-2">
				{#each filled as f (f.field_id)}
					<div>
						<dt class="text-xs text-slate-500 dark:text-slate-400">{f.name}</dt>
						<dd class="break-words">{show(f)}</dd>
					</div>
				{/each}
			</dl>
		{:else}
			<p class="mt-2 text-sm text-slate-500 dark:text-slate-400">None filled in yet.</p>
		{/if}
	</section>
{/if}
