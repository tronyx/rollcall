// Plain reasons for what went wrong adding a spool, each with what to do next.

import { ApiError } from '../api/client.ts';

export interface Problem {
	/** What happened, in plain words. */
	message: string;
	/** What to try next. */
	next: string;
}

/** Reading a product link failed. */
export function readProblem(err: unknown): Problem {
	if (err instanceof ApiError) {
		if (err.code === 'network')
			return {
				message: "Rollcall's server didn't answer.",
				next: 'Check your connection and try again, or press Enter manually.'
			};
		if (err.status === 400) {
			const msg = err.message.toLowerCase();
			if (msg.includes('valid url') || msg.includes('http and https'))
				return {
					message: "That isn't a web address Rollcall can open.",
					next: 'Paste the whole link, starting with https://, from the product page.'
				};
			if (msg.includes('private') || msg.includes('local'))
				return {
					message: 'That link points at your own network, which Rollcall doesn’t read.',
					next: 'Use the shop’s or maker’s public page, or press Enter manually.'
				};
		}
		// A failure inside the server: its message is already a whole sentence.
		if (err.status >= 500 && err.code !== 'unavailable')
			return {
				message: "Rollcall couldn't read that page: something went wrong on the server.",
				next: 'Try again in a moment, search the catalog above, or press Enter manually.'
			};
		return {
			message: `Rollcall couldn't read that page: ${err.message}.`,
			next: 'Search the catalog above, or press Enter manually.'
		};
	}
	return {
		message: "Rollcall couldn't read that page.",
		next: 'Search the catalog above, or press Enter manually.'
	};
}

/** Reading photos of a label failed. */
export function labelProblem(err: unknown): Problem {
	const next = 'Try a closer, sharper photo of the label, or press Enter manually.';
	if (err instanceof ApiError) {
		if (err.code === 'network')
			return {
				message: "Rollcall's server didn't answer.",
				next: 'Check your connection and try again, or press Enter manually.'
			};
		if (err.status >= 500 && err.code !== 'unavailable')
			return {
				message: "Rollcall couldn't read the label: something went wrong on the server.",
				next: 'Try again in a moment, or press Enter manually.'
			};
		// The server's message is a whole sentence. A 503 is the server's
		// side (it can't read text yet, or the AI step failed); anything else
		// is the photo (it couldn't be opened, or is too big).
		if (err.status === 503)
			return {
				message: sentence(err.message),
				next: "Reading labels isn't available right now. Try again later or ask an admin, or press Enter manually."
			};
		return { message: sentence(err.message), next };
	}
	// A photo the browser couldn't open, with its name.
	if (err instanceof Error && err.message) return { message: sentence(err.message), next };
	return { message: "Rollcall couldn't read the label.", next };
}

function sentence(s: string): string {
	const t = s.trim();
	const c = t.charAt(0).toUpperCase() + t.slice(1);
	return /[.!?]$/.test(c) ? c : `${c}.`;
}

/** Saving the new spool failed. */
export function saveProblem(err: unknown): Problem {
	if (err instanceof ApiError) {
		if (err.code === 'network')
			return {
				message: "Rollcall's server didn't answer, so the spool isn't saved yet.",
				next: 'Check your connection and press Save again. What you entered is still here.'
			};
		if (err.status === 400 || err.status === 422)
			return {
				message: err.message.charAt(0).toUpperCase() + err.message.slice(1),
				next: 'Fix that field and press Save again.'
			};
		if (err.status === 409)
			return {
				message: err.message.charAt(0).toUpperCase() + err.message.slice(1),
				next: 'Change the label code or name that clashes, then save.'
			};
		if (err.status === 403)
			return {
				message: "You can't add spools to that location.",
				next: 'Pick one of your own locations, or none.'
			};
	}
	return {
		message: 'The spool isn’t saved: something went wrong on the server.',
		next: 'Try Save again. If it keeps failing, the server log says why.'
	};
}
