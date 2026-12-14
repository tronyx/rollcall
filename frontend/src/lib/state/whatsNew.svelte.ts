/** Where this browser keeps the ids of the changelog entries it has shown. */
export const SEEN_KEY = 'rollcall.changelog-seen';

/**
 * The What's new window: `new` for the entries this browser hasn't seen,
 * `all` for the whole changelog. `loaded` turns true once the window has
 * read the changelog and decided whether to open.
 */
export const whatsNew = $state<{
	open: boolean;
	mode: 'new' | 'all';
	loaded: boolean;
	/** What this tab has seen, for when the browser won't keep it. */
	seenHere: string[];
}>({
	open: false,
	mode: 'new',
	loaded: false,
	seenHere: []
});

/** The whole changelog, for **Changelog** under Settings › About Rollcall. */
export function showChangelog(): void {
	whatsNew.mode = 'all';
	whatsNew.open = true;
}
