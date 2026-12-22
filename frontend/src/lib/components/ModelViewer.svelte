<script lang="ts">
	import type { ModelFile } from '#lib/api/types.ts';
	import type { Viewer } from '#lib/util/modelView.ts';
	import { fileSize } from '#lib/util/models.ts';

	// One model file in 3D: drag to turn, pinch or scroll to zoom. Large
	// files wait for a tap, so a phone doesn't download 200 MB by itself.
	let {
		file,
		onpicture
	}: {
		file: ModelFile;
		/** When set, a button saves the current view as the model's picture. */
		onpicture?: (image: Blob) => Promise<void>;
	} = $props();

	const AUTO_LOAD_BYTES = 40 * 1024 * 1024;

	let canvas = $state<HTMLCanvasElement>();
	let viewer: Viewer | null = null;
	let status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
	let error = $state<string | null>(null);
	let saving = $state(false);
	let saved = $state(false);
	let requested = $state<string | null>(null);

	const wanted = $derived(file.size_bytes <= AUTO_LOAD_BYTES || requested === file.id);

	$effect(() => {
		const f = file;
		const c = canvas;
		if (!c || !wanted) {
			status = 'idle';
			return;
		}
		let cancelled = false;
		status = 'loading';
		error = null;
		saved = false;
		(async () => {
			try {
				const { loadModel, showModel } = await import('#lib/util/modelView.ts');
				const object = await loadModel(f.url, f.format);
				if (cancelled) return;
				viewer = await showModel(c, object);
				if (cancelled) {
					viewer.dispose();
					viewer = null;
					return;
				}
				status = 'ready';
			} catch (e) {
				if (cancelled) return;
				status = 'error';
				error = e instanceof Error ? e.message : 'Could not show this file.';
			}
		})();
		return () => {
			cancelled = true;
			viewer?.dispose();
			viewer = null;
		};
	});

	async function savePicture() {
		if (!viewer || !onpicture) return;
		saving = true;
		try {
			await onpicture(await viewer.snapshot());
			saved = true;
		} finally {
			saving = false;
		}
	}

	const button =
		'rounded-lg bg-white/90 px-3 py-1.5 text-sm font-medium text-slate-800 shadow-sm ring-1 ring-slate-300 hover:bg-white disabled:opacity-50 dark:bg-slate-800/90 dark:text-slate-100 dark:ring-line-strong dark:hover:bg-slate-800';
</script>

<div
	class="relative aspect-square w-full overflow-hidden rounded-xl bg-slate-100 sm:aspect-[4/3] dark:bg-slate-800"
>
	<canvas
		bind:this={canvas}
		class="size-full touch-none {status === 'ready' ? '' : 'invisible'}"
		aria-label="3D view of {file.original_name}. Drag to turn, scroll or pinch to zoom."
	></canvas>
	{#if status !== 'ready'}
		<div
			class="absolute inset-0 flex flex-col items-center justify-center gap-2 p-4 text-center text-sm text-slate-600 dark:text-slate-300"
		>
			{#if status === 'loading'}
				<p>Loading {file.original_name}…</p>
			{:else if status === 'error'}
				<p class="text-red-700 dark:text-red-300">{error}</p>
			{:else}
				<p>{file.original_name} is {fileSize(file.size_bytes)}.</p>
				<button type="button" class={button} onclick={() => (requested = file.id)}>
					Show in 3D
				</button>
			{/if}
		</div>
	{/if}
	{#if status === 'ready'}
		<div class="absolute right-2 bottom-2 flex gap-2">
			<button type="button" class={button} onclick={() => viewer?.reset()}>Reset view</button>
			{#if onpicture}
				<button type="button" class={button} disabled={saving} onclick={savePicture}>
					{saved ? 'Picture saved' : saving ? 'Saving…' : 'Use as picture'}
				</button>
			{/if}
		</div>
	{/if}
</div>
