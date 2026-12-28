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
		/** The filament's colour, or null for an empty slot. */
		color: string | null;
		/** Percent left, or null when the printer doesn't know: a full ring. */
		remain: number | null;
		size: 'sm' | 'lg';
		/** The slot the printer is printing from. */
		active?: boolean;
		/** What a screen reader says, like "Slot 6, PLA, 97% left". */
		label: string;
	} = $props();

	const pct = $derived(remain == null ? 100 : Math.min(100, Math.max(0, Math.round(remain))));
	const fill = $derived(
		color
			? `background: conic-gradient(${color} 0 ${pct}%, var(--color-line) ${pct}% 100%)`
			: undefined
	);
</script>

<span
	class="relative inline-block shrink-0 rounded-full {size === 'sm' ? 'size-5.5' : 'size-13'} {color
		? ''
		: 'border-2 border-dashed border-line-strong'} {active
		? 'ring-2 ring-accent-500 ring-offset-2 ring-offset-card'
		: ''}"
	style={fill}
	role={color && remain != null ? 'progressbar' : 'img'}
	aria-label={label}
	aria-valuemin={color && remain != null ? 0 : undefined}
	aria-valuemax={color && remain != null ? 100 : undefined}
	aria-valuenow={color && remain != null ? pct : undefined}
	aria-current={active ? 'true' : undefined}
>
	{#if color}
		<span
			class="absolute rounded-full {size === 'sm'
				? 'inset-1.5 bg-card'
				: 'inset-4.25 bg-raised ring-2 ring-line-strong ring-inset'}"
		></span>
	{/if}
</span>
