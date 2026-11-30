/**
 * Focuses an element as soon as it appears: the first field of a form or
 * the confirm button that a click just revealed, so keyboard and
 * screen-reader users land on it instead of the top of the page.
 */
export function autofocus(node: HTMLElement, enabled: boolean = true) {
	if (enabled) queueMicrotask(() => node.focus({ preventScroll: false }));
}
