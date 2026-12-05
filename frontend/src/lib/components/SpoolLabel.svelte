<script lang="ts">
	import type { Filament, Spool } from '#lib/api/types.ts';
	import { qrPath } from '#lib/util/label.ts';
	import { fieldText, TEXT_MM, type LabelDesign } from '#lib/util/labelDesign.ts';

	let {
		spool,
		filament = null,
		link,
		design
	}: {
		spool: Spool;
		filament?: Filament | null;
		link: string;
		design: LabelDesign;
	} = $props();

	const qr = $derived(qrPath(link));
	// Text scales with the label's height so every size keeps the same look.
	const unit = $derived(design.height_mm / 30);
	// The QR code fills the height, but leaves narrow labels room for the text.
	const qrMm = $derived(Math.min(design.height_mm - 3 * unit, design.width_mm * 0.45));
	const lines = $derived(
		design.lines.map((l) => ({ ...l, value: fieldText(l, spool, filament) })).filter((l) => l.value)
	);
	const footer = $derived(
		design.footer ? fieldText({ field: design.footer }, spool, filament) : ''
	);
	const swatch = $derived(
		!spool.color_hex
			? 'repeating-conic-gradient(#cbd5e1 0 25%, #fff 0 50%) 50% / 2mm 2mm'
			: spool.color_hex_secondary
				? `linear-gradient(135deg, ${spool.color_hex} 50%, ${spool.color_hex_secondary} 50%)`
				: spool.color_hex
	);
</script>

<!-- Printed in black on white whatever the screen's theme, at the label's real size. -->
<article
	class="spool-label flex overflow-hidden bg-white text-black"
	class:flex-row-reverse={design.qr === 'right'}
	style:width="{design.width_mm}mm"
	style:height="{design.height_mm}mm"
	style:padding="{1.5 * unit}mm"
	style:gap="{1.5 * unit}mm"
	style:font-size="{TEXT_MM.md * unit}mm"
	aria-label="Label for {spool.color_name} {spool.material_code}"
>
	{#if design.qr !== 'none'}
		<svg
			viewBox="0 0 {qr.size} {qr.size}"
			class="shrink-0 self-center"
			style:width="{qrMm}mm"
			style:height="{qrMm}mm"
			shape-rendering="crispEdges"
			role="img"
			aria-label="QR code linking to this spool"
		>
			<rect width={qr.size} height={qr.size} fill="#fff" />
			<path d={qr.d} fill="#000" />
		</svg>
	{/if}
	<div class="flex min-w-0 flex-1 flex-col justify-between leading-tight">
		<div class="min-w-0">
			{#each lines as l, i (i)}
				<p
					class={l.size === 'xl' || l.size === 'lg' ? 'line-clamp-2 break-words' : 'truncate'}
					class:font-bold={l.bold}
					style:font-size="{TEXT_MM[l.size] * unit}mm"
				>
					{l.value}
				</p>
			{/each}
		</div>
		{#if design.swatch || footer}
			<div class="flex items-center justify-between gap-1">
				{#if design.swatch}
					<span
						class="shrink-0 rounded-full border border-black"
						style:width="{3.2 * unit}mm"
						style:height="{3.2 * unit}mm"
						style:background={swatch}
						style:print-color-adjust="exact"
					></span>
				{/if}
				{#if footer}<span class="ml-auto truncate font-mono font-bold">{footer}</span>{/if}
			</div>
		{/if}
	</div>
</article>
