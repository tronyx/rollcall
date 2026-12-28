<script lang="ts">
	// A ring that fills with a print's progress, drawn around the printer's picture.
	let {
		percent,
		size,
		stroke,
		label = 'Print progress'
	}: {
		/** Percent done, 0 to 100. */
		percent: number;
		/** Width and height in pixels. */
		size: number;
		/** The ring's thickness in pixels. */
		stroke: number;
		label?: string;
	} = $props();

	const id = $props.id();
	const value = $derived(Math.min(100, Math.max(0, Math.round(percent))));
	const r = $derived((size - stroke) / 2);
	const length = $derived(2 * Math.PI * r);
</script>

<svg
	width={size}
	height={size}
	viewBox="0 0 {size} {size}"
	class="-rotate-90"
	role="progressbar"
	aria-label={label}
	aria-valuemin={0}
	aria-valuemax={100}
	aria-valuenow={value}
>
	<defs>
		<linearGradient id="{id}-fill" x1="0" y1="0" x2="1" y2="1">
			<stop offset="0" stop-color="var(--color-accent-500)" />
			<stop offset="1" stop-color="var(--color-amber-500)" />
		</linearGradient>
	</defs>
	<circle cx={size / 2} cy={size / 2} {r} fill="none" stroke-width={stroke} class="stroke-line" />
	<!-- At 0 % the round cap alone would still show a dot. -->
	<circle
		cx={size / 2}
		cy={size / 2}
		{r}
		fill="none"
		stroke="url(#{id}-fill)"
		stroke-opacity={value > 0 ? 1 : 0}
		stroke-width={stroke}
		stroke-linecap="round"
		stroke-dasharray={length}
		stroke-dashoffset={length * (1 - value / 100)}
		class="motion-safe:transition-[stroke-dashoffset] motion-safe:duration-700"
	/>
</svg>
