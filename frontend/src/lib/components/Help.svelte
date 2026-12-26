<script lang="ts" module>
	// One bubble open at a time (popover="manual" doesn't do it by itself).
	let closeOpen: (() => void) | undefined;
</script>

<script lang="ts">
	import { onDestroy } from 'svelte';
	import { HELP, helpDocUrl, type HelpEntry, type HelpId } from '#lib/help.ts';
	import { hosting } from '#lib/state/hosting.svelte.ts';

	let {
		id,
		label
	}: {
		/** Which explanation: a key of HELP in $lib/help. */
		id: HelpId;
		/** What the field is called, for the button's name: "Help: <label>". */
		label?: string;
	} = $props();

	const uid = $props.id();
	const bubbleId = `${uid}-help`;
	const entry = $derived<HelpEntry>(HELP[id]);
	// A hosted Rollcall connects only to internet addresses: a help that
	// suggests a local one says that instead.
	const text = $derived(hosting.hosted && entry.hosted ? entry.hosted : entry.text);
	const doc = $derived(entry.doc ? helpDocUrl(entry.doc) : undefined);

	let button = $state<HTMLButtonElement>();
	let bubble = $state<HTMLDivElement>();
	let open = $state(false);
	// Opened by a click or tap: it stays until Escape or a click elsewhere.
	// Opened by pointing at it: it goes when the pointer leaves the ?, and
	// lets the pointer through to the field under it.
	let pinned = $state(false);
	let leaveTimer: ReturnType<typeof setTimeout> | undefined;

	const MARGIN = 8;

	/** The browser's Popover API, which puts the bubble on top of everything,
	 * dialogs included. It's a manual popover: Escape and clicks elsewhere are
	 * handled here, so a bubble that pointing opened doesn't take the Escape
	 * meant for a dialog. Without the API (an older browser, the tests) the
	 * bubble is a plain element shown and hidden here. */
	const native =
		typeof HTMLElement !== 'undefined' && typeof HTMLElement.prototype.showPopover === 'function';

	function place() {
		if (!button || !bubble) return;
		const b = button.getBoundingClientRect();
		const vw = document.documentElement.clientWidth || window.innerWidth;
		const vh = window.innerHeight;
		// On a narrow screen the bubble takes the width, less a margin each side.
		const narrow = vw < 480;
		bubble.style.width = narrow ? `${vw - 2 * MARGIN}px` : '';
		const w = bubble.offsetWidth;
		const h = bubble.offsetHeight;
		const left = narrow ? MARGIN : Math.max(MARGIN, Math.min(b.left, vw - w - MARGIN));
		// Below the button, or above it when there's no room below.
		let top = b.bottom + 6;
		if (top + h > vh - MARGIN && b.top - 6 - h >= MARGIN) top = b.top - 6 - h;
		bubble.style.left = `${left}px`;
		bubble.style.top = `${Math.max(MARGIN, top)}px`;
	}

	function show(pin: boolean) {
		clearTimeout(leaveTimer);
		pinned = pinned || pin;
		if (open) return;
		if (closeOpen) closeOpen();
		open = true;
		closeOpen = hide;
		if (native) {
			try {
				bubble!.showPopover();
			} catch {
				// Already shown, or taken out of the page.
			}
		} else {
			// Shown now, so it can be measured; the template agrees once it updates.
			bubble!.hidden = false;
		}
		place();
		window.addEventListener('scroll', place, true);
		window.addEventListener('resize', place);
		document.addEventListener('keydown', onKey, true);
		document.addEventListener('pointerdown', onOutside, true);
	}

	function hide() {
		clearTimeout(leaveTimer);
		pinned = false;
		if (!open) return;
		open = false;
		if (closeOpen === hide) closeOpen = undefined;
		if (native) {
			try {
				bubble!.hidePopover();
			} catch {
				// Already hidden by the browser (Escape, a click elsewhere).
			}
		}
		window.removeEventListener('scroll', place, true);
		window.removeEventListener('resize', place);
		document.removeEventListener('keydown', onKey, true);
		document.removeEventListener('pointerdown', onOutside, true);
	}

	function onKey(e: KeyboardEvent) {
		if (e.key !== 'Escape') return;
		const inside = bubble?.contains(document.activeElement);
		// A bubble that pointing opened leaves Escape to the dialog it's in.
		if (!pinned && !inside) return;
		// Otherwise Escape closes the bubble, not the dialog.
		e.stopPropagation();
		e.preventDefault();
		hide();
		if (inside) button?.focus();
	}

	function onOutside(e: PointerEvent) {
		const t = e.target as Node;
		if (button?.contains(t) || bubble?.contains(t)) return;
		hide();
	}

	function onClick(e: MouseEvent) {
		// Not the browser's own popovertarget toggle: a click on a bubble that
		// pointing opened pins it instead of closing it. Inside a <label> or a
		// form, nothing else happens either.
		e.preventDefault();
		e.stopPropagation();
		if (open && pinned) hide();
		else show(true);
	}

	function onEnter(e: PointerEvent) {
		if (e.pointerType !== 'mouse') return;
		show(false);
	}

	function onLeave(e: PointerEvent) {
		if (e.pointerType !== 'mouse' || pinned) return;
		clearTimeout(leaveTimer);
		leaveTimer = setTimeout(() => {
			if (!pinned) hide();
		}, 150);
	}

	/** Tabbing on past the button and the bubble closes it. */
	function onFocusOut(e: FocusEvent) {
		const to = e.relatedTarget as Node | null;
		if (!to || button?.contains(to) || bubble?.contains(to)) return;
		hide();
	}

	/** The browser closed it (a manual popover only closes when told to). */
	function onToggle(e: Event) {
		if ((e as ToggleEvent).newState === 'closed' && open) hide();
	}

	onDestroy(hide);
</script>

<button
	bind:this={button}
	type="button"
	class="help-btn inline-flex size-4 shrink-0 items-center justify-center rounded-full align-middle hover:text-accent-700 focus-visible:text-accent-700 dark:hover:text-accent-400 dark:focus-visible:text-accent-400 {open
		? 'text-accent-700 dark:text-accent-400'
		: 'text-slate-500 dark:text-slate-400'}"
	aria-label="Help: {label ?? id}"
	aria-expanded={open}
	aria-controls={bubbleId}
	popovertarget={native ? bubbleId : undefined}
	onclick={onClick}
	onpointerenter={onEnter}
	onpointerleave={onLeave}
	onfocusout={onFocusOut}
>
	<svg viewBox="0 0 16 16" class="size-4" aria-hidden="true" fill="none">
		<circle cx="8" cy="8" r="7" stroke="currentColor" stroke-width="1.5" />
		<path
			d="M6.2 6.2a1.9 1.9 0 1 1 2.6 1.75c-.5.2-.8.6-.8 1.1v.45"
			stroke="currentColor"
			stroke-width="1.5"
			stroke-linecap="round"
		/>
		<circle cx="8" cy="11.6" r=".9" fill="currentColor" />
	</svg>
</button>
<div
	bind:this={bubble}
	id={bubbleId}
	role="note"
	popover={native ? 'manual' : undefined}
	hidden={open || native ? undefined : true}
	class="help-bubble m-0 w-72 max-w-[calc(100vw-1rem)] rounded-xl bg-card p-3 text-left text-sm font-normal text-slate-700 shadow-lg ring-1 ring-line dark:text-slate-200 {pinned
		? ''
		: 'pointer-events-none'}"
	ontoggle={onToggle}
	onfocusout={onFocusOut}
>
	<p>{text}</p>
	{#if doc}
		<a
			href={doc}
			target="_blank"
			rel="noopener"
			class="mt-2 inline-block font-medium text-accent-700 hover:underline dark:text-accent-400"
		>
			More in the docs <span aria-hidden="true">↗</span>
		</a>
	{/if}
</div>

<style>
	/* Out of the flow like any popover, placed by script next to the button. */
	.help-bubble {
		position: fixed;
		inset: auto;
		border: 0;
		overflow: visible;
		z-index: 60;
	}
	/* Without the Popover API the bubble is a plain element, shown with
	   `hidden` off. */
	.help-bubble[hidden] {
		display: none;
	}
	/* The app gives every button on a touch screen a 44px box; the ? keeps a
	   small one in the label's line, with room to tap around it. */
	@media (pointer: coarse) {
		.help-btn {
			min-height: 1.75rem;
			min-width: 1.75rem;
			margin: -0.375rem;
		}
	}
</style>
