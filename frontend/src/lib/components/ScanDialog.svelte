<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import type { CatalogMatch, CatalogSize, Filament, ScanResult, Spool } from '#lib/api/types.ts';
	import Modal from '#lib/components/Modal.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import RefillDialog from '#lib/components/RefillDialog.svelte';
	import { page } from '$app/state';
	import { addingFor, scanned, takeScan } from '#lib/state/scan.svelte.ts';
	import { grams } from '#lib/util/format.ts';
	import { classify } from '#lib/util/scan.ts';
	import { spoolPlace } from '#lib/util/shelf.ts';

	let result = $state<ScanResult | null>(null);
	let filaments = $state<Filament[]>([]);
	let pick = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const name = (f: {
		brand_name: string;
		material_code: string;
		product_name: string | null;
		color_name: string;
	}) => `${f.brand_name} ${f.product_name ?? f.material_code} ${f.color_name}`;
	const sizeLabel = (s: CatalogSize) =>
		`${s.weight_g >= 1000 ? `${s.weight_g / 1000} kg` : `${s.weight_g} g`} · ${s.diameter_mm} mm`;

	// A new scan: open what it names, or show what Rollcall knows of it.
	$effect(() => {
		const text = scanned.text;
		if (text == null) return;
		scanned.text = null;
		// A page taking the scans (a stocktake) gets it instead.
		if (!takeScan(text)) handle(text);
	});

	async function handle(text: string) {
		const s = classify(text, window.location.origin, BASE_PATH);
		if (s.kind === 'spool') return goto(resolve('/spools/[id]', { id: s.id }));
		if (s.kind === 'location') return goto(`${resolve('/')}?location_id=${s.id}`);
		error = null;
		try {
			const r = await api.barcode(s.code);
			if (r.spool_id) {
				result = null;
				return goto(resolve('/spools/[id]', { id: r.spool_id }));
			}
			result = r;
			// The filaments are only for linking the code to one.
			if (!r.filament && !filaments.length && canWrite()) {
				filaments = (await api.filaments()).sort((a, b) => name(a).localeCompare(name(b)));
			}
		} catch (e) {
			result = {
				code: s.code,
				spool_id: null,
				filament: null,
				spools: [],
				restock_from: null,
				catalog: []
			};
			error = e instanceof ApiError ? e.message : "Couldn't look that code up.";
		}
	}

	async function link(e: SubmitEvent) {
		e.preventDefault();
		if (!result || !pick) return;
		busy = true;
		error = null;
		try {
			result = await api.linkBarcode(result.code, pick);
			pick = '';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not link it.';
		} finally {
			busy = false;
		}
	}

	async function unlink() {
		if (!result) return;
		busy = true;
		try {
			await api.unlinkBarcode(result.code);
			result = { ...result, filament: null, spools: [], restock_from: null };
			if (!filaments.length) filaments = await api.filaments();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not unlink it.';
		} finally {
			busy = false;
		}
	}

	function close() {
		result = null;
		error = null;
	}

	// "Add another": Add spool(s), from your newest spool of the linked filament.
	let restock = $state<Spool | null>(null);
	let restockOpen = $state(false);
	async function addAnother() {
		if (!result?.restock_from) return;
		busy = true;
		error = null;
		try {
			restock = await api.spool(result.restock_from);
			close();
			restockOpen = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not load that filament.';
		} finally {
			busy = false;
		}
	}
	function added(s: Spool) {
		restockOpen = false;
		goto(resolve('/spools/[id]', { id: s.id }));
	}

	// "Add a new spool": the Spools page opens "Add spool", and the code is
	// linked to the new spool's filament once it is saved.
	function addNew(match: CatalogMatch | null = null) {
		if (!result) return;
		addingFor.code = result.code;
		addingFor.match = match;
		close();
		if (page.route.id !== '/') goto(resolve('/'));
	}
</script>

<Modal
	bind:open={() => result != null, (open) => open || close()}
	title="Scanned {result?.code ?? ''}"
	width="lg"
	padded={false}
>
	{#snippet heading()}
		Scanned <span class="font-mono text-base break-all">{result?.code}</span>
	{/snippet}
	{#if result}
		<div class="space-y-3 p-4">
			{#if result.filament}
				{@const f = result.filament}
				<div class="flex items-center gap-3">
					<ColorSwatch of={f} size="sm" label={f.color_name} />
					<p class="min-w-0 flex-1 font-medium">{name(f)}</p>
					<button
						type="button"
						data-write
						class="text-sm text-slate-500 hover:text-red-600 disabled:opacity-50 dark:text-slate-400"
						disabled={busy}
						onclick={unlink}
					>
						Unlink
					</button>
				</div>
				{#if result.spools.length}
					<ul class="divide-y divide-slate-200 dark:divide-line-soft">
						{#each result.spools as s (s.id)}
							<li>
								<a
									href={resolve('/spools/[id]', { id: s.id })}
									onclick={close}
									class="flex items-center justify-between gap-2 py-2 text-sm hover:text-accent-700"
								>
									<span>
										{s.status}{s.spool_count > 1 ? ` · ${s.spool_count} spools` : ''}{spoolPlace(s)
											? ` · ${spoolPlace(s)}`
											: ''}
									</span>
									<span class="tabular-nums">{grams(s.remaining_weight_g)} →</span>
								</a>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="text-sm text-slate-600 dark:text-slate-300">
						{canWrite() ? 'You have none of it left.' : 'None of it is left.'}
					</p>
				{/if}
				{#if canWrite() && result.restock_from}
					<button type="button" data-write class="btn-primary" disabled={busy} onclick={addAnother}>
						Add another
					</button>
				{/if}
			{:else if !canWrite()}
				<!-- Linking a code to a filament is a change, so a view-only account isn't offered it. -->
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Rollcall doesn't know this code yet. Someone who can make changes can link it to a
					filament.
				</p>
				{@render inCatalog(result.catalog)}
			{:else}
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Rollcall doesn't know this code yet. Is it a filament you don't have yet? Add a spool of
					it, and the code is linked to that filament when you save.
				</p>
				{@render inCatalog(result.catalog)}
				<button type="button" data-write class="btn-primary" onclick={() => addNew()}>
					Add a new spool
				</button>
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Or pick the filament it's on, and the next scan of it shows your spools of that filament.
				</p>
				<form class="flex gap-2" onsubmit={link}>
					<select bind:value={pick} required class="field w-full" aria-label="Filament">
						<option value="" disabled>Pick a filament</option>
						{#each filaments as f (f.id)}<option value={f.id}>{name(f)}</option>{/each}
					</select>
					<button type="submit" disabled={busy || !pick} class="btn-primary shrink-0">
						Link
					</button>
				</form>
			{/if}
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
		</div>
	{/if}
</Modal>

<!-- The catalog's filaments whose box carries the code. -->
{#snippet inCatalog(matches: CatalogMatch[])}
	{#if matches.length}
		<div class="space-y-1">
			<p id="scan-in-catalog" class="field-label">In the catalog</p>
			<ul aria-labelledby="scan-in-catalog" class="divide-y divide-slate-200 dark:divide-line-soft">
				{#each matches as m, i (i)}
					<li class="flex items-center gap-2 py-2">
						<ColorSwatch of={m.entry} size="sm" label="{m.entry.color_name} swatch" />
						<span class="min-w-0 flex-1">
							<span class="block truncate text-sm font-medium">{name(m.entry)}</span>
							<span class="block text-xs text-slate-500 dark:text-slate-400">
								{sizeLabel(m.size)}
							</span>
						</span>
						{#if canWrite()}
							<button
								type="button"
								data-write
								class="btn-primary shrink-0 px-3 py-1 text-sm"
								aria-label="Add spool: {name(m.entry)}, {sizeLabel(m.size)}"
								onclick={() => addNew(m)}
							>
								Add spool
							</button>
						{/if}
					</li>
				{/each}
			</ul>
		</div>
	{/if}
{/snippet}

<RefillDialog bind:open={restockOpen} spool={restock} onCreated={added} onMerged={added} />
