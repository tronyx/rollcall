// Etsy: the address Etsy sends you back to after signing in, and how a read
// of the orders is told.

/** The callback URL to register for your Etsy app: Rollcall's Etsy page,
 * at `path` (with the sub-path, if any). */
export function etsyCallbackUrl(origin: string, path: string): string {
	return `${origin.replace(/\/+$/, '')}/${path.replace(/^\/+/, '')}`;
}

/** What a read of the Etsy orders changed, in a few words. */
export function syncSummary(added: number, updated: number): string {
	const parts: string[] = [];
	if (added) parts.push(`${added} new order${added === 1 ? '' : 's'}`);
	if (updated) parts.push(`${updated} order${updated === 1 ? '' : 's'} moved on`);
	return parts.length ? parts.join(', ') : 'Nothing new';
}
