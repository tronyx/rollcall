<script lang="ts">
	import { swatchColor } from '#lib/util/swatch.ts';

	let {
		hex,
		secondary = null,
		size = 'md',
		label = '',
		surface = 'page',
		class: extra = '',
		style = ''
	}: {
		hex: string | null | undefined;
		secondary?: string | null;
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
	const color = $derived(swatchColor(hex));
	const second = $derived(color ? swatchColor(secondary) : null);
</script>

<!-- The one swatch for a filament's color, wherever it shows: a spool seen from
     the side, with its hub at the larger sizes. app.css draws it (.swatch). -->
<span
	class="swatch relative inline-flex shrink-0 items-center justify-center rounded-full {sizes[
		size
	]} {extra}"
	style:--sw={color}
	style:--sw2={second}
	{style}
	data-empty={color ? undefined : ''}
	data-surface={surface === 'page' ? undefined : surface}
	role={label ? 'img' : undefined}
	aria-label={label || undefined}
	aria-hidden={label ? undefined : 'true'}
	title={label || undefined}
>
	{#if size === 'md' || size === 'lg'}
		<span class="swatch-hub size-1/3 rounded-full bg-slate-50 dark:bg-slate-900"></span>
	{/if}
</span>
