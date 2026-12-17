<script lang="ts">
	// An OpenSpool tag Rollcall didn't write: the spools of yours it could be,
	// for you to pick, or a new spool filled in from it. Nothing is picked for you.
	// Picking one links the tag's serial number to it, so the tag opens it
	// next time; a tag on another spool moves only once you say so.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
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

	let {
		tag = $bindable(null),
		serial = null
	}: {
		tag: OpenSpoolRead | null;
		/** The tag's serial number, upper-case hex, to link to the spool picked. */
		serial?: string | null;
	} = $props();

	let matches = $state<Spool[] | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	/** A picked spool, waiting for "Move it from …?". */
	let asking = $state<{ spool: Spool; from: string } | null>(null);
	/** A picked spool the tag couldn't be linked to, and why. */
	let unlinked = $state<{ spool: Spool; why: string } | null>(null);

	const what = $derived(
		tag ? [tag.brand ?? 'Generic', tag.type, tag.subtype].filter(Boolean).join(' ') : ''
	);

	$effect(() => {
		const t = tag;
		if (!t) return;
		matches = null;
		error = null;
		asking = null;
		unlinked = null;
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

	function open(s: Spool) {
		close();
		goto(resolve('/spools/[id]', { id: s.id }));
	}

	/**
	 * Links the tag to the spool picked, then opens it. When it can't be
	 * linked, the dialog says why and offers to open the spool anyway, so
	 * nobody thinks the tag will open it next time.
	 */
	async function pick(s: Spool, move = false) {
		if (!serial || !canWrite()) return open(s);
		busy = true;
		unlinked = null;
		try {
			await api.linkSpoolTag(s.id, serial, move);
		} catch (e) {
			asking = null;
			if (e instanceof ApiError && e.code === 'tag_on_other_spool' && !move) {
				const other = e.data?.spool as { name?: string } | null | undefined;
				asking = { spool: s, from: other?.name ?? 'another spool' };
			} else {
				const why = e instanceof ApiError ? e.message : "Couldn't reach Rollcall.";
				unlinked = { spool: s, why };
			}
			return;
		} finally {
			busy = false;
		}
		open(s);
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
								onclick={(e) => {
									e.preventDefault();
									if (!busy) pick(s);
								}}
								class="flex items-center gap-2 py-2 text-sm hover:text-orange-700"
							>
								<ColorSwatch of={s} size="sm" />
								<!-- The label code is what tells two alike spools apart, so
								     the name gives way on a phone and the code doesn't. -->
								<span class="min-w-0 flex-1 truncate">
									{spoolLabel({ ...s, label_code: null })}
								</span>
								{#if s.label_code}
									<span class="shrink-0 font-mono">#{s.label_code}</span>
								{/if}
								<span class="shrink-0 tabular-nums">{grams(s.remaining_weight_g)} →</span>
							</a>
						</li>
					{/each}
				</ul>
				{#if unlinked}
					<div class="flex flex-wrap items-center gap-2 text-sm">
						<p class="text-red-600 dark:text-red-400" role="alert">
							The tag isn't linked: {unlinked.why}
						</p>
						<button
							type="button"
							class="btn-outline"
							onclick={() => unlinked && open(unlinked.spool)}
						>
							Open it anyway
						</button>
					</div>
				{:else if asking}
					<ConfirmInline
						message="Move it from {asking.from}?"
						confirm="Move"
						cancel="Keep it there"
						{busy}
						onconfirm={() => asking && pick(asking.spool, true)}
						oncancel={() => asking && open(asking.spool)}
					/>
				{:else if serial && canWrite()}
					<p class="text-xs text-slate-500 dark:text-slate-400">
						Picking one links this tag to it, so the tag opens it next time.
					</p>
				{/if}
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
