<script lang="ts">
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

	function open() {
		draft = Object.fromEntries(fields.map((f) => [f.field_id, f.value ?? '']));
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

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const btn =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
</script>

{#if fields.length || (!readonly && spool.access === 'owner')}
	<section class={card}>
		<div class="flex items-center justify-between gap-2">
			<h2 class="font-semibold">Custom fields</h2>
			{#if !readonly && !editing && fields.length}
				<button type="button" class={btn} onclick={open}>Edit</button>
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
						<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
							{f.name}
						</span>
						<CustomFieldInput
							bind:value={draft[f.field_id]}
							kind={f.kind}
							choices={f.choices}
							label={f.name}
							class={input}
						/>
					</label>
				{/each}
				<div class="flex gap-2 sm:col-span-2">
					<button
						type="submit"
						disabled={saving}
						class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
					>
						{saving ? 'Saving…' : 'Save'}
					</button>
					<button type="button" class={btn} onclick={() => (editing = false)}>Cancel</button>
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
