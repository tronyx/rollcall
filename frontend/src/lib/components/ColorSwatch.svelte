<script lang="ts">
	import type { Finish, MultiColor } from '#lib/api/types.ts';
	import { swatchFill, swatchLook, type SwatchSource } from '#lib/util/swatch.ts';

	let {
		of = null,
		hex = undefined,
		secondary = undefined,
		colors = undefined,
		multi = undefined,
		finish = undefined,
		size = 'md',
		label = '',
		surface = 'page',
		class: extra = '',
		style = ''
	}: {
		/** The spool, filament or catalog entry to draw: its colors, finish and so on. */
		of?: SwatchSource | null;
		/** One color, where there is no filament to hand over. The props below likewise, and they win over `of`. */
		hex?: string | null;
		secondary?: string | null;
		colors?: readonly string[] | null;
		multi?: MultiColor | null;
		finish?: Finish | null;
		/** `xs` sits in a line of text; `md` and `lg` show the spool's hub; `custom` takes its size from `class` or `style`. */
		size?: 'xs' | 'sm' | 'md' | 'lg' | 'custom';
		/** What a screen reader says. Leave it out where the color's name is right next to it. */
		label?: string;
		/** What it sits on: the page (light or dark with the mode), something always dark, or a printed label. */
		surface?: 'page' | 'dark' | 'paper';
		class?: string;
		style?: string;
	} = $props();

	const sizes = { xs: 'size-3.5', sm: 'size-6', md: 'size-12', lg: 'size-16', custom: '' };
	const hub = $derived(size === 'md' || size === 'lg');
	const paper = $derived(surface === 'paper');

	const look = $derived(
		swatchLook({
			...of,
			...(hex !== undefined && { color_hex: hex, color_hexes: null }),
			...(secondary !== undefined && { color_hex_secondary: secondary }),
			...(colors !== undefined && { color_hexes: colors }),
			...(multi !== undefined && { multi_color: multi }),
			...(finish !== undefined && { finish })
		})
	);
	// Paper gets the colors and nothing else: no sheen, and a blend drawn as
	// plain parts, which a label printer can manage.
	const kind = $derived(paper && look.kind === 'gradient' ? 'split' : look.kind);
	const clear = $derived(!paper && look.opacity !== null ? look.opacity : null);
	const many = $derived(look.colors.length > 1);
	const fill = $derived(
		many || clear !== null
			? swatchFill(look.colors, kind, (c) =>
					clear === null ? c : `color-mix(in srgb, ${c} ${clear}%, transparent)`
				)
			: null
	);
	const rim = $derived(
		many && !paper
			? swatchFill(
					look.colors,
					kind,
					(c) => `color-mix(in oklab, ${c} var(--sw-keep), var(--sw-toward))`
				)
			: null
	);
</script>

<!-- The one swatch for a filament's color, wherever it shows: a spool seen from
     the side, with its hub at the larger sizes. app.css draws it (.swatch),
     finish included. -->
<span
	class="swatch relative inline-flex shrink-0 items-center justify-center rounded-full {sizes[
		size
	]} {extra}"
	style:--sw={look.colors[0] ?? null}
	style:--sw2={look.colors.at(-1) ?? null}
	style:--sw-fill={fill}
	style:--sw-rim-fill={rim}
	{style}
	data-empty={look.kind === 'none' ? '' : undefined}
	data-finish={paper || look.kind === 'none' ? undefined : (look.finish ?? undefined)}
	data-hub={hub && !paper ? '' : undefined}
	data-surface={surface === 'page' ? undefined : surface}
	role={label ? 'img' : undefined}
	aria-label={label || undefined}
	aria-hidden={label ? undefined : 'true'}
	title={label || undefined}
>
	{#if hub}
		<span class="swatch-hub relative size-1/3 rounded-full bg-slate-50 dark:bg-slate-900"></span>
	{/if}
</span>
