/** A change the server announced on `/api/events`. */
export interface Change {
	topic: string;
	client: string | null;
}

/** A random id for this tab, sent with every request so it can skip its own changes. */
export function newClientId(): string {
	// crypto.randomUUID needs HTTPS, and Rollcall is often reached over plain HTTP.
	const bytes = new Uint8Array(12);
	crypto.getRandomValues(bytes);
	return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

/** The change in an event's data, or null if it isn't one. */
export function parseChange(data: string): Change | null {
	try {
		const c = JSON.parse(data);
		if (typeof c?.topic !== 'string') return null;
		return { topic: c.topic, client: typeof c.client === 'string' ? c.client : null };
	} catch {
		return null;
	}
}

/** Whether a listener for `topics` (null for all) should hear `change`, sent to tab `me`. */
export function wants(topics: readonly string[] | null, change: Change, me: string): boolean {
	if (change.client === me) return false;
	return change.topic === '*' || topics === null || topics.includes(change.topic);
}
