<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import type { Filament, ScanResult } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { scanned } from '#lib/state/scan.svelte.ts';
	import { grams } from '#lib/util/format.ts';
	import { classify } from '#lib/util/scan.ts';

	let dialog = $state<HTMLDialogElement>();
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

	$effect(() => {
		if (!dialog) return;
		if (result && !dialog.open) dialog.showModal();
		if (!result && dialog.open) dialog.close();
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
			if (!r.filament && !filaments.length) {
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

	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
</script>

<dialog
	bind:this={dialog}
	onclose={close}
	class="m-0 mt-auto max-h-[92dvh] w-full max-w-none overflow-y-auto rounded-t-2xl bg-slate-50 p-0 text-slate-900 shadow-2xl backdrop:bg-black/50 sm:m-auto sm:max-w-lg sm:rounded-2xl dark:bg-slate-900 dark:text-slate-100"
	aria-labelledby="scan-title"
>
	{#if result}
		<div
			class="flex items-center justify-between border-b border-slate-200 px-4 py-3 dark:border-slate-800"
		>
			<h2 id="scan-title" class="min-w-0 text-lg font-semibold">
				Scanned <span class="font-mono text-base break-all">{result.code}</span>
			</h2>
			<button
				type="button"
				onclick={close}
				class="-my-1 flex size-11 shrink-0 items-center justify-center rounded-lg text-2xl leading-none text-slate-500 hover:bg-slate-100 dark:text-slate-400 dark:hover:bg-slate-800"
				aria-label="Close"
			>
				×
			</button>
		</div>
		<div class="space-y-3 p-4">
			{#if result.filament}
				{@const f = result.filament}
				<div class="flex items-center gap-3">
					<ColorSwatch hex={f.color_hex} size="sm" label={f.color_name} />
					<p class="min-w-0 flex-1 font-medium">{name(f)}</p>
					<button
						type="button"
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
						You have none of it left. Add the new spool with <strong>+ Add spool</strong>.
					</p>
				{/if}
			{:else}
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Rollcall doesn't know this code yet. Pick the filament it's on, and the next scan of it
					shows your spools of that filament.
				</p>
				<form class="flex gap-2" onsubmit={link}>
					<select bind:value={pick} required class={input} aria-label="Filament">
						<option value="" disabled>Pick a filament</option>
						{#each filaments as f (f.id)}<option value={f.id}>{name(f)}</option>{/each}
					</select>
					<button
						type="submit"
						disabled={busy || !pick}
						class="shrink-0 rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
					>
						Link
					</button>
				</form>
			{/if}
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
		</div>
	{/if}
</dialog>
