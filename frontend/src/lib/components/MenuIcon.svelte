<script lang="ts" module>
	// Simple line icons for menus, drawn on a 24×24 grid with round strokes.
	const PATHS = {
		sliders:
			'M4 7h9M17 7h3M4 17h3M11 17h9M15 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM9 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z',
		pin: 'M12 21s-7-6.2-7-11a7 7 0 0 1 14 0c0 4.8-7 11-7 11zM12 12.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z',
		user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0',
		phone: 'M8 3h8a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM11 18h2',
		bell: 'M6 16V11a6 6 0 0 1 12 0v5l2 2H4l2-2zM10 21h4',
		bot: 'M5 9h14v10H5zM12 5v4M9 13.5h0M15 13.5h0M9 16.5h6M12 4h0',
		fields: 'M4 5h16v4H4zM4 15h16v4H4zM7 7h4M7 17h4',
		sheet: 'M6 3h9l4 4v14H6zM15 3v4h4M9 12h7M9 16h7M12.5 12v8',
		users:
			'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20a6.5 6.5 0 0 1 13 0M16 4.3a3.5 3.5 0 0 1 0 6.4M18 14a6.5 6.5 0 0 1 3.5 6',
		flask: 'M9 3h6M10 3v6L4.5 19a1.5 1.5 0 0 0 1.3 2h12.4a1.5 1.5 0 0 0 1.3-2L14 9V3M7 15h10',
		archive: 'M3 4h18v4H3zM5 8v12h14V8M10 12h4',
		sparkle:
			'M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2zM19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8z',
		mail: 'M3 6h18v12H3zM3 7l9 6 9-6',
		spool: 'M4 4h16M4 20h16M7 4v16M17 4v16M7 8h10M7 12h10M7 16h10',
		printer: 'M5 3h14v18H5zM5 8h14M8 11h8v5H8zM8 18.5h8',
		list: 'M6 3h12v18l-2-1.5-2 1.5-2-1.5-2 1.5-2-1.5L6 21zM9 8h6M9 12h6M9 16h4',
		chart: 'M4 20h16M7 16v-5M12 16V6M17 16v-8',
		clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2',
		tag: 'M3 12V4h8l10 10-8 8zM7.5 8.5h0',
		cube: 'M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
		bag: 'M5 8h14l-1 13H6zM9 8V6a3 3 0 0 1 6 0v2',
		calculator: 'M6 3h12v18H6zM9 6h6v3H9zM9 13h0M12 13h0M15 13h0M9 17h0M12 17h0M15 17h0',
		exchange: 'M4 8h15l-4-4M20 16H5l4 4',
		palette:
			'M12 3a9 9 0 1 0 0 18c1.1 0 1.7-.9 1.4-1.9l-.3-.9a1.6 1.6 0 0 1 1.5-2.2H17a4 4 0 0 0 4-4c0-5-4-9-9-9zM7.5 12h0M9.5 7.5h0M14.5 7.5h0',
		toggle: 'M8 7h8a5 5 0 0 1 0 10H8A5 5 0 0 1 8 7zM8 14.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z',
		more: 'M5 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM19 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2z',
		scale: 'M12 4v16M8 20h8M5 7h14M5 7l-2.5 6a2.7 2.7 0 0 0 5 0zM19 7l-2.5 6a2.7 2.7 0 0 0 5 0z',
		nfc: 'M7 9a5 5 0 0 1 0 6M11 6.5a9 9 0 0 1 0 11M15 4a13 13 0 0 1 0 16',
		screen: 'M3 5h18v11H3zM9 20h6M12 16v4',
		terminal: 'M3 5h18v14H3zM7 9l3 3-3 3M12 15h5',
		pencil: 'M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19zM14.5 6.5l3 3',
		info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5h0',
		plus: 'M12 5v14M5 12h14',
		trash: 'M4 7h16M10 4h4M6 7l1 13h10l1-13M10 11v5M14 11v5',
		move: 'M4 12h15M14 7l5 5-5 5',
		merge: 'M6 4v4a6 6 0 0 0 6 6v6M18 4v4a6 6 0 0 1-6 6',
		split: 'M12 20v-6M12 14a6 6 0 0 1-6-6V4M12 14a6 6 0 0 0 6-6V4',
		flame:
			'M12 3c1 3.5 5 5.5 5 10.5a5 5 0 0 1-10 0c0-2.5 1.3-4.2 2.5-5.2.3 2 1.2 3.2 2.5 3.2 0-3-1-5.5 0-8.5z',
		thermometer: 'M10 5a2 2 0 0 1 4 0v9.5a4 4 0 1 1-4 0zM12 10v7',
		heat: 'M3 20h18M7 16c-1.5-2 1.5-4 0-7M12 16c-1.5-2 1.5-4 0-7M17 16c-1.5-2 1.5-4 0-7',
		droplet: 'M12 3s6 6.3 6 11a6 6 0 0 1-12 0c0-4.7 6-11 6-11z'
	} as const;
	export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
	let { name, class: cls = 'size-5' }: { name: IconName; class?: string } = $props();
</script>

<svg
	viewBox="0 0 24 24"
	fill="none"
	stroke="currentColor"
	stroke-width="1.75"
	stroke-linecap="round"
	stroke-linejoin="round"
	class={cls}
	aria-hidden="true"
>
	<path d={PATHS[name]} />
</svg>
