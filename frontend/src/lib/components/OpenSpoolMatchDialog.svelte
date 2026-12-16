<script lang="ts">
	// An OpenSpool tag Rollcall didn't write: the spools of yours it could be,
	// for you to pick, or a new spool filled in from it. Nothing is picked for you.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import { addingFromTag } from '#lib/state/scan.svelte.ts';
	import { grams } from '#lib/util/format.ts';
	import {
		openSpoolDraft,
		openSpoolMatches,
		type OpenSpoolRead
	} from '#lib/util/openspoolMatch.ts';
	import { spoolLabel } from '#lib/util/prints.ts';

	let { tag = $bindable(null) }: { tag: OpenSpoolRead | null } = $props();

	let matches = $state<Spool[] | null>(null);
	let error = $state<string | null>(null);

	const what = $derived(
		tag ? [tag.brand ?? 'Generic', tag.type, tag.subtype].filter(Boolean).join(' ') : ''
	);

	$effect(() => {
		const t = tag;
		if (!t) return;
		matches = null;
		error = null;
		Promise.all([api.spools(), api.filaments()])
			.then(([spools, filaments]) => {
				if (tag === t) matches = openSpoolMatches(spools, filaments, t);
			})
			.catch((e) => {
				if (tag !== t) return;
				matches = [];
				error = e instanceof ApiError ? e.message : "Couldn't load your spools.";
			});
	});

	function close() {
		tag = null;
	}

	function addNew() {
		if (!tag) return;
		addingFromTag.draft = openSpoolDraft(tag);
		close();
		if (page.route.id !== '/') goto(resolve('/'));
	}
</script>

<Modal
	bind:open={() => tag != null, (open) => open || close()}
	title="OpenSpool tag"
	width="lg"
	padded={false}
>
	{#if tag}
		<div class="space-y-3 p-4">
			<div class="flex items-center gap-3">
				<ColorSwatch hex={tag.color_hex} size="sm" label="Tag color" />
				<p class="min-w-0 flex-1 font-medium">{what}</p>
				{#if tag.color_hex}
					<span class="font-mono text-sm text-slate-500 dark:text-slate-400">
						{tag.color_hex}
					</span>
				{/if}
			</div>
			<p class="text-sm text-slate-600 dark:text-slate-300">
				Rollcall didn't write this tag, so it doesn't say which spool it's on.
			</p>
			{#if matches == null}
				<p class="text-sm text-slate-500 dark:text-slate-400" role="status">Looking…</p>
			{:else if matches.length}
				<p id="openspool-fits" class="field-label">Your spools that fit, closest first</p>
				<ul
					aria-labelledby="openspool-fits"
					class="divide-y divide-slate-200 dark:divide-slate-800"
				>
					{#each matches as s (s.id)}
						<li>
							<a
								href={resolve('/spools/[id]', { id: s.id })}
								onclick={close}
								class="flex items-center gap-2 py-2 text-sm hover:text-orange-700"
							>
								<ColorSwatch of={s} size="sm" />
								<span class="min-w-0 flex-1 truncate">{spoolLabel(s)}</span>
								<span class="tabular-nums">{grams(s.remaining_weight_g)} →</span>
							</a>
						</li>
					{/each}
				</ul>
			{:else if !error}
				<p class="text-sm text-slate-600 dark:text-slate-300">None of your spools fit it.</p>
			{/if}
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
			{#if canWrite()}
				<button type="button" data-write class="btn-primary" onclick={addNew}>
					Add as a new spool
				</button>
			{/if}
		</div>
	{/if}
</Modal>
