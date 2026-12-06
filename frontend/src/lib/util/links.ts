// Links that came from somewhere else: a product page saved on a filament.

/**
 * A web link safe to put in an `href`, with the site's name to show for it.
 * Null for anything that isn't an http or https address (a `javascript:` link,
 * a bare word, something that doesn't parse), which then shows as plain text.
 */
export function webLink(url: string | null | undefined): { href: string; host: string } | null {
	if (!url) return null;
	try {
		const u = new URL(url.trim());
		if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
		return { href: u.href, host: u.hostname };
	} catch {
		return null;
	}
}
