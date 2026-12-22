<script lang="ts">
	import { api, ApiError, latestOnly, SUPERSEDED } from '#lib/api/client.ts';
	import type { CatalogEntry, CatalogSize, CatalogSource } from '#lib/api/types.ts';
	import { CATALOG_LABELS, CATALOG_LINKS, sourceJoiner } from '#lib/util/catalog.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import { onMount } from 'svelte';

	let {
		onpick,
		off = $bindable(false)
	}: {
		onpick: (entry: CatalogEntry, size: CatalogSize | null) => void;
		/** True once the server says the catalog is turned off. */
		off?: boolean;
	} = $props();

	let q = $state('');
	let results = $state<CatalogEntry[]>([]);
	let searching = $state(false);
	let searched = $state(false);
	let error = $state<string | null>(null);
	// The sources that answered; all of them until a search says otherwise.
	let sources = $state<CatalogSource[]>(['ofd', 'spoolmandb', 'rollcall']);
	// Where a result comes from, after its name: the Open Filament Database,
	// the usual source, goes unsaid.
	const BADGES: Record<CatalogSource, string> = {
		ofd: '',
		spoolmandb: ' · SpoolmanDB',
		rollcall: ' · Rollcall'
	};
	// A newer search cancels the one before it, so an old answer can't replace a new one.
	const newest = latestOnly();

	// Loads the catalog on the server while you type, and hides the search
	// where it's turned off.
	onMount(() => {
		api
			.catalog('', 1)
			.then((r) => {
				if (!r.enabled) off = true;
			})
			.catch(() => {
				// Couldn't ask: the search stays, and says what's wrong when used.
			});
	});

	// Search as you type, waiting for a pause.
	$effect(() => {
		const query = q.trim();
		if (query.length < 2) {
			results = [];
			searched = false;
			return;
		}
		const t = setTimeout(() => search(query), 300);
		return () => clearTimeout(t);
	});

	async function search(query: string) {
		searching = true;
		error = null;
		try {
			const r = await newest((signal) => api.catalog(query, 20, { signal }));
			if (r === SUPERSEDED) return;
			if (!r.enabled) off = true;
			results = r.results;
			sources = r.sources.map((s) => s.source);
			searched = true;
			searching = false;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not search the catalog.';
			searching = false;
		}
	}

	const sizeLabel = (s: CatalogSize) =>
		`${s.weight_g >= 1000 ? `${s.weight_g / 1000} kg` : `${s.weight_g} g`} · ${s.diameter_mm} mm`;

	const chip =
		'rounded-full px-2 py-0.5 text-xs font-medium ring-1 ring-slate-300 hover:bg-orange-50 hover:ring-orange-400 dark:ring-line-strong dark:hover:bg-slate-700';
</script>

{#if !off}
	<div class="space-y-2">
		<label class="block">
			<span class="field-label"> Search the community catalog </span>
			<input
				type="search"
				bind:value={q}
				placeholder="Brand, material and color, like “Polymaker PETG blue”"
				class="field mt-1 w-full"
				autocomplete="off"
			/>
		</label>
		{#if error}
			<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
		{:else if searching && !results.length}
			<p class="text-sm text-slate-500 dark:text-slate-400">Searching…</p>
		{:else if searched && !results.length}
			<p class="text-sm text-slate-500 dark:text-slate-400">
				Nothing in the catalog matches. Try fewer words.
			</p>
		{/if}
		{#if results.length}
			<ul
				class="max-h-72 divide-y divide-slate-200 overflow-y-auto rounded-xl bg-white ring-1 ring-slate-200 dark:divide-line-soft dark:bg-slate-800 dark:ring-line-strong"
			>
				<!-- By place, not by id: two sources' files can repeat an id, and a
				     repeated key would stop the whole page. -->
				{#each results as e, i (i)}
					<li class="flex items-start gap-3 px-3 py-2">
						<ColorSwatch of={e} size="sm" label="{e.color_name} swatch" />
						<div class="min-w-0 flex-1">
							<button
								type="button"
								class="block text-left text-sm hover:underline"
								onclick={() => onpick(e, e.sizes[0] ?? null)}
							>
								<span class="font-medium">{e.color_name}</span>
								<span class="text-slate-500 dark:text-slate-400">
									· {e.brand_name}
									{e.product_name}{e.discontinued ? ' · discontinued' : ''}{BADGES[e.source]}
								</span>
							</button>
							{#if e.sizes.length > 1}
								<div class="mt-1 flex flex-wrap gap-1">
									{#each e.sizes as s, i (i)}
										<button type="button" class={chip} onclick={() => onpick(e, s)}>
											{sizeLabel(s)}
										</button>
									{/each}
								</div>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		{/if}
		<p class="text-xs text-slate-500 dark:text-slate-400">
			From {#each sources as s, i (s)}{sourceJoiner(i, sources.length, s)}<a
					href={CATALOG_LINKS[s]}
					target="_blank"
					rel="noopener noreferrer"
					class="underline"
				>
					{CATALOG_LABELS[s]}
				</a>{/each}. You review everything before saving.
		</p>
	</div>
{/if}
