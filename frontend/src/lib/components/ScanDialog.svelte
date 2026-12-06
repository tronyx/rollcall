<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import type { Filament, ScanResult } from '#lib/api/types.ts';
	import Modal from '#lib/components/Modal.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { scanned } from '#lib/state/scan.svelte.ts';
	import { grams } from '#lib/util/format.ts';
	import { classify } from '#lib/util/scan.ts';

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

	// A new scan: open what it names, or show what Rollcall knows of it.
	$effect(() => {
		const text = scanned.text;
		if (text == null) return;
		scanned.text = null;
		handle(text);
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
			result = { code: s.code, spool_id: null, filament: null, spools: [] };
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
			result = { ...result, filament: null, spools: [] };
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
					<ul class="divide-y divide-slate-200 dark:divide-slate-800">
						{#each result.spools as s (s.id)}
							<li>
								<a
									href={resolve('/spools/[id]', { id: s.id })}
									onclick={close}
									class="flex items-center justify-between gap-2 py-2 text-sm hover:text-orange-700"
								>
									<span>
										{s.status}{s.spool_count > 1
											? ` · ${s.spool_count} spools`
											: ''}{s.location_name ? ` · ${s.location_name}` : ''}
									</span>
									<span class="tabular-nums">{grams(s.remaining_weight_g)} →</span>
								</a>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="text-sm text-slate-600 dark:text-slate-300">
						{#if canWrite()}
							You have none of it left. Add the new spool with <strong>+ Add spool</strong>.
						{:else}
							None of it is left.
						{/if}
					</p>
				{/if}
			{:else if !canWrite()}
				<!-- Linking a code to a filament is a change, so a view-only account isn't offered it. -->
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Rollcall doesn't know this code yet. Someone who can make changes can link it to a
					filament.
				</p>
			{:else}
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Rollcall doesn't know this code yet. Pick the filament it's on, and the next scan of it
					shows your spools of that filament.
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
