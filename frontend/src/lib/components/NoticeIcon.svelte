<script lang="ts" module>
	/** What a notice is: its icon says which, its colors follow the theme. */
	export type NoticeKind = 'info' | 'success' | 'warning' | 'error';

	// A filled shape with a mark cut into it, on a 24×24 grid. The shape and
	// its color say what kind of notice it is, the same in every theme: an
	// amber triangle is a warning whether the notice around it is tinted
	// orange, green or purple. A note has no status, so it takes the theme's
	// own color.
	const ICONS: Record<NoticeKind, { shape: string; mark: string; look: string; ink: string }> = {
		info: {
			shape: 'M12 2.5a9.5 9.5 0 1 0 0 19 9.5 9.5 0 0 0 0-19z',
			mark: 'M12 11.2v5.3M12 7.6h.01',
			look: 'fill-orange-700 stroke-orange-700 dark:fill-orange-400 dark:stroke-orange-400',
			ink: 'stroke-white dark:stroke-slate-950'
		},
		success: {
			shape: 'M12 2.5a9.5 9.5 0 1 0 0 19 9.5 9.5 0 0 0 0-19z',
			mark: 'M7.6 12.4l3 3 5.8-6.3',
			look: 'fill-emerald-600 stroke-emerald-600',
			ink: 'stroke-white'
		},
		warning: {
			shape: 'M12 3.4 2.3 20.2h19.4z',
			mark: 'M12 10v4.6M12 17.4h.01',
			// The darker edge is what shows on a light notice, where amber alone is faint.
			look: 'fill-amber-400 stroke-amber-700 dark:stroke-amber-400',
			ink: 'stroke-amber-950'
		},
		error: {
			shape: 'M8.3 3h7.4L21 8.3v7.4L15.7 21H8.3L3 15.7V8.3z',
			mark: 'M9 9l6 6M15 9l-6 6',
			look: 'fill-red-600 stroke-red-600',
			ink: 'stroke-white'
		}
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
	const icon = $derived(ICONS[kind]);
</script>

<svg
	viewBox="0 0 24 24"
	class="size-[18px] shrink-0 {extra}"
	fill="none"
	stroke-linecap="round"
	stroke-linejoin="round"
	role="img"
	aria-label={LABELS[kind]}
>
	<path d={icon.shape} class={icon.look} stroke-width="2" />
	<path d={icon.mark} class={icon.ink} stroke-width="2.2" />
</svg>
