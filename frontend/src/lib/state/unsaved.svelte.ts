// Edit forms with changes not saved yet. Each form says when it has some
// with `unsaved`; the root layout asks once before a link, the back button
// or a section switch takes the page away, and the browser asks before the
// tab is closed or reloaded.
import { onMount } from 'svelte';

type Guard = { dirty: () => boolean; what: string; warning?: string };

const guards = new Set<Guard>();

/** Watches a form until the returned function is called. Use `unsaved`
 * in a component; this is for code that isn't one. */
export function watch(dirty: () => boolean, what: string, warning?: string): () => void {
	const guard = { dirty, what, warning };
	guards.add(guard);
	return () => {
		guards.delete(guard);
	};
}

/**
 * Warns before leaving while `dirty()` is true. `what` names what would be
 * lost, as in "your changes to {what}": "the spool", "the printer". For
 * something on the page that isn't a change to save, such as a code that
 * is shown only once, give `warning`: a sentence that is asked with
 * "Leave this page?" in place of naming `what`.
 */
export function unsaved(dirty: () => boolean, what: string, warning?: string) {
	onMount(() => watch(dirty, what, warning));
}

/** What has changes not saved, in the order the forms came on the page. */
export function pending(): string[] {
	return [...guards].filter((g) => g.dirty()).map((g) => g.what);
}

/** "Leave without saving your changes to the spool and the printer?", or
 * null when there's nothing to lose. */
export function question(whats: string[]): string | null {
	const names = [...new Set(whats)];
	if (!names.length) return null;
	const list =
		names.length === 1
			? names[0]
			: `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
	return `Leave without saving your changes to ${list}?`;
}

/** Whether to go ahead: yes when nothing is unsaved, else what the person
 * answers. */
export function okToLeave(ask: (q: string) => boolean = (q) => confirm(q)): boolean {
	const dirty = [...guards].filter((g) => g.dirty());
	const q = question(dirty.filter((g) => !g.warning).map((g) => g.what));
	const warnings = [...new Set(dirty.flatMap((g) => (g.warning ? [g.warning] : [])))];
	if (q === null && !warnings.length) return true;
	return ask([...warnings, q ?? 'Leave this page?'].join(' '));
}

/** Puts empty text and missing values on a par, and object keys in order,
 * so a form compares equal to what it was filled from. */
function plain(v: unknown): unknown {
	if (v === '' || v === undefined) return null;
	if (Array.isArray(v)) return v.map(plain);
	if (v && typeof v === 'object') {
		return Object.fromEntries(
			Object.keys(v)
				.sort()
				.map((k) => [k, plain((v as Record<string, unknown>)[k])])
		);
	}
	return v;
}

/** Whether a form's values differ from the ones it was saved with. False
 * while there's nothing saved to compare with. */
export function changed(form: unknown, saved: unknown): boolean {
	if (saved === null || saved === undefined) return false;
	return JSON.stringify(plain(form)) !== JSON.stringify(plain(saved));
}
