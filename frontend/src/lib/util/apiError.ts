// What a failed request says on the page.

/** Shown for a failure inside the server, in place of its own words. */
export const SERVER_TROUBLE = 'Something went wrong on the Rollcall server. Try again in a moment.';

/**
 * The message for a failed request. The server writes its 4xx messages for the
 * person using Rollcall, so those show as they are. A 5xx is the server's own
 * trouble: its text (a database error, a proxy's error page) helps nobody on
 * the page, so a plain line shows instead. The one exception is 503
 * `unavailable`, which Rollcall sends on purpose with a message that says what
 * couldn't be reached, such as the catalog or a notification service.
 */
export function errorMessage(
	status: number,
	code: string | null | undefined,
	message: string | null | undefined
): string {
	if (status >= 500) return code === 'unavailable' && message ? message : SERVER_TROUBLE;
	return message || `Request failed (${status})`;
}
