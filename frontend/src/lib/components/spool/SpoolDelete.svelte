<script lang="ts">
	// Deleting the spool, with archiving offered in its place.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { autofocus } from '#lib/actions/focus.ts';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	let confirmDelete = $state(false);
	$effect(() => view.hold('delete', confirmDelete));

	async function remove() {
		view.busy = true;
		try {
			await api.deleteSpool(spool.id);
			await goto(resolve('/'));
		} catch (e) {
			view.actionError = e instanceof ApiError ? e.message : 'Could not delete the spool.';
		} finally {
			view.busy = false;
		}
	}
</script>

<section class="card max-lg:order-3" class:hidden={!view.isOwner}>
	{#if confirmDelete}
		<p class="text-sm">
			Delete this {spool.spool_count > 1 ? `entry (${spool.spool_count} spools)` : 'spool'} and its weight
			history? This can't be undone. To keep the history, archive it instead.
		</p>
		<div class="mt-3 flex flex-wrap gap-2">
			<button
				type="button"
				disabled={view.busy}
				onclick={remove}
				class="rounded-lg bg-red-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
				use:autofocus
			>
				Delete
			</button>
			<button
				type="button"
				class="btn-press"
				disabled={view.busy}
				onclick={async () => {
					if (await view.quickSave({ status: 'archived' })) confirmDelete = false;
				}}
			>
				Archive instead
			</button>
			<button type="button" class="btn-press" onclick={() => (confirmDelete = false)}>
				Cancel
			</button>
		</div>
	{:else}
		<button
			type="button"
			class="text-sm font-semibold text-red-600 dark:text-red-400"
			onclick={() => (confirmDelete = true)}
		>
			Delete {spool.spool_count > 1 ? 'entry' : 'spool'}…
		</button>
	{/if}
</section>
