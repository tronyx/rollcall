<script lang="ts">
	// Reads photos of a spool's label or box, and finds the catalog entries
	// that may be its filament.
	import { api } from '#lib/api/client.ts';
	import type { CatalogEntry, ParseDraft, ParseResult } from '#lib/api/types.ts';
	import { labelProblem, type Problem } from '#lib/util/addSpoolErrors.ts';
	import { MAX_LABEL_PHOTOS, shrinkPhoto } from '#lib/util/labelPhoto.ts';
	import { labelMatches, labelQueries } from '#lib/util/labelMatch.ts';
	import Notice from './Notice.svelte';

	let {
		error = $bindable(null),
		disabled = false,
		signal,
		onstart,
		onread,
		onfound
	}: {
		/** Why the photos couldn't be read. */
		error?: Problem | null;
		/** Something else is being read: a product page. */
		disabled?: boolean;
		/** Aborted when what the photos were read for is gone (the dialog was
		 * closed or started again): a read then stops, and says nothing. */
		signal?: AbortSignal;
		/** Called as the photos start to be read. */
		onstart: () => void;
		/** What the label said. */
		onread: (read: ParseResult) => void;
		/** The catalog entries that may be the label's filament, once looked for. */
		onfound: (found: CatalogEntry[]) => void;
	} = $props();

	let reading = $state(false);
	let input = $state<HTMLInputElement>();
	// The read under way, stopped when this goes away (the form moved on to
	// another step) or when `signal` says to.
	let current: AbortController | null = null;
	$effect(() => () => current?.abort());

	async function read(files: FileList | null) {
		const picked = Array.from(files ?? []).slice(0, MAX_LABEL_PHOTOS);
		if (input) input.value = '';
		if (!picked.length) return;
		current?.abort();
		const mine = new AbortController();
		current = mine;
		if (signal?.aborted) mine.abort();
		signal?.addEventListener('abort', () => mine.abort(), { once: true });
		const stopped = () => mine.signal.aborted;
		reading = true;
		error = null;
		onstart();
		try {
			const photos = await Promise.all(picked.map(shrinkPhoto));
			if (stopped()) return;
			const res = await api.readLabel(photos, { signal: mine.signal });
			if (stopped()) return;
			onread(res);
			const found = await catalogFor(res.draft);
			if (stopped()) return;
			onfound(found);
		} catch (err) {
			if (!stopped()) error = labelProblem(err);
		} finally {
			if (current === mine) {
				current = null;
				reading = false;
			}
		}
	}

	// The catalog entries that are the label's filament: the most exact search
	// that finds any. A catalog that is off or can't be reached finds none.
	async function catalogFor(d: ParseDraft): Promise<CatalogEntry[]> {
		for (const q of labelQueries(d)) {
			try {
				const r = await api.catalog(q, 50);
				if (!r.enabled) return [];
				const found = labelMatches(r.results, d);
				if (found.length) return found;
			} catch {
				return [];
			}
		}
		return [];
	}
</script>

<div class="space-y-2 px-4 pb-4">
	<button
		type="button"
		disabled={reading || disabled}
		class="flex w-full items-center justify-center gap-2 rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-line-strong disabled:opacity-60 dark:text-slate-200"
		onclick={() => input?.click()}
	>
		<svg
			viewBox="0 0 24 24"
			class="h-5 w-5"
			fill="none"
			stroke="currentColor"
			stroke-width="1.8"
			aria-hidden="true"
		>
			<path
				d="M4 8.5A2.5 2.5 0 0 1 6.5 6h1.6l1.4-2h5l1.4 2h1.6A2.5 2.5 0 0 1 20 8.5v9a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5z"
			/><circle cx="12" cy="13" r="3.5" />
		</svg>
		{reading ? 'Reading the label…' : 'Read a label'}
	</button>
	<input
		bind:this={input}
		type="file"
		accept="image/*"
		multiple
		class="hidden"
		data-testid="label-photos"
		onchange={(e) => read(e.currentTarget.files)}
	/>
	<p class="text-xs text-slate-500 dark:text-slate-400">
		Take or pick a photo of the spool's label or its box, up to {MAX_LABEL_PHOTOS}. The text on it
		gives the brand, material, color, temperatures and lot number, and you check them before saving.
		If an AI step is set up, it fills in what the text doesn't show.
	</p>
	{#if error}
		<Notice kind="error">
			<p class="font-medium">{error.message}</p>
			<p class="mt-0.5">{error.next}</p>
		</Notice>
	{/if}
</div>
