<script lang="ts">
	// The picture of a printer or dryer: the photo someone attached, or else our
	// own drawing of its model. The drawings are files bundled with the app, not
	// user input, so they go in as markup and take their colors from the theme.
	import { drawingStem, loadDrawing, loadedDrawing, type Kind } from '#lib/drawings/catalog.ts';
	import { serverUrl } from '#lib/api/client.ts';

	let {
		kind,
		model = null,
		photoUrl = null,
		name = '',
		size = 64,
		sizeClass = '',
		decorative = false
	}: {
		kind: Kind;
		model?: string | null;
		/** The attached picture's server path (`/api/photos/{id}/file`), if any. It replaces the drawing. */
		photoUrl?: string | null;
		/** The machine's name, for the photo's description. */
		name?: string;
		/** Width and height in pixels. */
		size?: number;
		/** Tailwind size classes in place of `size`, for a picture that grows with its card. */
		sizeClass?: string;
		/** Hidden from screen readers, for a picture beside text that already names the machine. */
		decorative?: boolean;
	} = $props();

	const box = $derived(sizeClass ? undefined : `width: ${size}px; height: ${size}px`);
	const label = $derived(`Drawing of ${model?.trim() || `a ${kind}`}`);
	const stem = $derived(drawingStem(kind, model));
	// Shown at once when another card already loaded it; else fetched, with the
	// box keeping its size meanwhile.
	let markup = $state('');
	$effect(() => {
		const k = kind;
		const s = stem;
		const have = loadedDrawing(k, s);
		if (have !== undefined) {
			markup = have;
			return;
		}
		let current = true;
		loadDrawing(k, s).then((m) => {
			if (current) markup = m;
		});
		return () => {
			current = false;
		};
	});
</script>

{#if photoUrl}
	<img
		src={serverUrl(photoUrl)}
		alt={decorative ? '' : `Picture of ${name || model || `a ${kind}`}`}
		width={size}
		height={size}
		class="shrink-0 rounded-lg object-contain {sizeClass}"
		style={box}
	/>
{:else}
	<span
		role={decorative ? undefined : 'img'}
		aria-label={decorative ? undefined : label}
		aria-hidden={decorative ? 'true' : undefined}
		class="block shrink-0 text-slate-700 dark:text-slate-300 [&>svg]:size-full {sizeClass}"
		style={box}
	>
		<!-- eslint-disable-next-line svelte/no-at-html-tags -->
		{@html markup}
	</span>
{/if}
