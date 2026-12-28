<script lang="ts">
	// A printer slot as a spool seen from the side: the ring fills with how
	// much filament is left, in the filament's colour. An empty slot is dashed.
	let {
		color,
		remain,
		size,
		active = false,
		label
	}: {
		/** The filament's colour as `#RRGGBB`, or null for an empty slot. One it can't read draws grey. */
		color: string | null;
		/** Percent left, or null when the printer doesn't know: a full ring. */
		remain: number | null;
		size: 'sm' | 'lg';
		/** The slot the printer is printing from. */
		active?: boolean;
		/** What a screen reader says, like "AMS 2 · slot 1, PLA, 97% left". */
		label: string;
	} = $props();

	const empty = $derived(color == null);
	const paint = $derived(
		color && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(color) ? color : 'var(--color-slate-400)'
	);
	const pct = $derived(remain == null ? 100 : Math.min(100, Math.max(0, Math.round(remain))));
	// The ring's thickness; the hole is cut out, so it shows what is behind the card.
	const band = $derived(size === 'sm' ? 6 : 17);
	const fill = $derived(
		`background: conic-gradient(${paint} 0 ${pct}%, var(--color-line) ${pct}% 100%);` +
			` mask-image: radial-gradient(circle closest-side, transparent calc(100% - ${band}px), #000 calc(100% - ${band}px + 0.5px));`
	);
	const known = $derived(!empty && remain != null);
</script>

<span
	class="relative inline-block shrink-0 rounded-full {size === 'sm' ? 'size-5.5' : 'size-13'} {empty
		? 'border-2 border-dashed border-line-strong'
		: ''} {active ? 'ring-2 ring-accent-500 ring-offset-2 ring-offset-card' : ''}"
	role={known ? 'progressbar' : 'img'}
	aria-label={label}
	aria-valuemin={known ? 0 : undefined}
	aria-valuemax={known ? 100 : undefined}
	aria-valuenow={known ? pct : undefined}
	aria-current={active ? 'true' : undefined}
>
	{#if !empty}
		<span class="absolute inset-0 rounded-full" style={fill} data-fill={pct}></span>
		<!-- A thin outline on both edges, so a white spool shows on a light card and a black one on a dark card. -->
		<span class="absolute inset-0 rounded-full ring-1 ring-line-strong ring-inset"></span>
		<span
			class="absolute rounded-full {size === 'sm'
				? 'inset-1.5 ring-1'
				: 'inset-4.25 ring-2'} ring-line-strong"
		></span>
	{/if}
</span>
