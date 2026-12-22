// A file of the app that couldn't be fetched when a part of it loads on
// first use: after the server is updated, an open page asks for the old
// version's files, which are gone. Each browser words it its own way.

const MESSAGES = [
	'Failed to fetch dynamically imported module', // Chrome, Edge
	'error loading dynamically imported module', // Firefox
	'Importing a module script failed', // Safari
	'Unable to preload CSS' // Vite, for a part's styles
];

/** Whether `e` says a part of the app couldn't be loaded. */
export function isChunkLoadError(e: unknown): boolean {
	const message =
		e instanceof Error
			? e.message
			: typeof e === 'string'
				? e
				: String((e as { message?: unknown })?.message ?? '');
	return MESSAGES.some((m) => message.includes(m));
}
