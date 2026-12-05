// A row that scrolls sideways fades out at whichever end has more to see.
// The fade itself is the `scroll-fade-x` class in app.css; this keeps its two
// widths (`--fade-start`, `--fade-end`) in step with where the row is scrolled.

/** How wide each fade should be, given where the row is scrolled. */
export function fadeWidths(
	scrollLeft: number,
	clientWidth: number,
	scrollWidth: number,
	size = 28
): { start: number; end: number } {
	const max = Math.max(0, scrollWidth - clientWidth);
	const at = Math.min(Math.max(0, scrollLeft), max);
	// A pixel of slack: fractional widths leave some rows a hair "scrollable".
	return { start: at > 1 ? size : 0, end: max - at > 1 ? size : 0 };
}

export function scrollFade(node: HTMLElement) {
	const update = () => {
		const { start, end } = fadeWidths(node.scrollLeft, node.clientWidth, node.scrollWidth);
		node.style.setProperty('--fade-start', `${start}px`);
		node.style.setProperty('--fade-end', `${end}px`);
	};
	update();
	node.addEventListener('scroll', update, { passive: true });
	// The row's width and its chips both change: the window, the filters.
	const resized = typeof ResizeObserver === 'function' ? new ResizeObserver(update) : null;
	resized?.observe(node);
	const changed = new MutationObserver(update);
	changed.observe(node, { childList: true, subtree: true, characterData: true });
	return {
		destroy() {
			node.removeEventListener('scroll', update);
			resized?.disconnect();
			changed.disconnect();
		}
	};
}
