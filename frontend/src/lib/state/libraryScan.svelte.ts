import type { Job, LibraryScan } from '#lib/api/types.ts';

/**
 * The scan of the library folder this tab knows about: the job, running or
 * ended, and why one couldn't be started. The button and the status below
 * the page's header share it.
 */
export const libraryScan = $state<{ job: Job<LibraryScan> | null; error: string | null }>({
	job: null,
	error: null
});
