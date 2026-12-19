// A click beside a list of cards puts the selected card away: in the box
// around the list, but off the cards, the selected card's panel and any
// control. The press decides too, judged as it happens: a pick that takes
// its list away on the press (the spool picker) moves the click that
// follows onto what holds the cards, in Firefox.

const CONTROLS = 'li, button, a, input, select, textarea, label, dialog, form';

/**
 * Handlers for `<svelte:window onpointerdowncapture={…pressed} onclick={…clicked} />`.
 * `parts` gives the list of cards (its parent is the box) and the panel, when shown.
 */
export function clickOff(parts: () => { grid?: Element; panel?: Element }, away: () => void) {
	function isOff(t: EventTarget | null) {
		const { grid, panel } = parts();
		if (!grid || !(t instanceof Element)) return false;
		const box = grid.parentElement;
		if (!box?.contains(t) || panel?.contains(t)) return false;
		return !t.closest(CONTROLS);
	}
	let pressedOff = true;
	return {
		pressed(e: PointerEvent) {
			pressedOff = isOff(e.target);
		},
		clicked(e: MouseEvent) {
			const off = pressedOff;
			pressedOff = true;
			if (off && isOff(e.target)) away();
		}
	};
}
