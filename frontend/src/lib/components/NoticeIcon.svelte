<script lang="ts" module>
	/** What a notice is: its icon says which, its colors follow the theme. */
	export type NoticeKind = 'info' | 'success' | 'warning' | 'error';

	// Line icons on a 24×24 grid, like the menu's.
	const ICONS: Record<NoticeKind, string> = {
		info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5h0',
		success: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12.5l2.7 2.7L16 9.5',
		warning: 'M12 4 2.8 19.5h18.4zM12 10v4.5M12 17.2h0',
		error: 'M8.3 3h7.4L21 8.3v7.4L15.7 21H8.3L3 15.7V8.3zM9.2 9.2l5.6 5.6M14.8 9.2l-5.6 5.6'
	};
	const LABELS: Record<NoticeKind, string> = {
		info: 'Note',
		success: 'Done',
		warning: 'Warning',
		error: 'Error'
	};

	/** A tint of the theme's color, so notices match whichever theme is on. */
	export const NOTICE_TINT =
		'bg-orange-50 text-orange-950 ring-1 ring-orange-200 dark:bg-orange-950/70 dark:text-orange-50 dark:ring-orange-900';
</script>

<script lang="ts">
	let { kind = 'info', class: extra = '' }: { kind?: NoticeKind; class?: string } = $props();
</script>

<svg
	viewBox="0 0 24 24"
	class="size-[18px] shrink-0 text-orange-700 dark:text-orange-300 {extra}"
	fill="none"
	stroke="currentColor"
	stroke-width="2"
	stroke-linecap="round"
	stroke-linejoin="round"
	role="img"
	aria-label={LABELS[kind]}
>
	<path d={ICONS[kind]} />
</svg>
