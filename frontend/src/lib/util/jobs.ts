import type { Job, LibraryScan } from '#lib/api/types.ts';

/** Whether the job is still going. */
export function isRunning(job: Pick<Job, 'state'> | null | undefined): boolean {
	return job?.state === 'running';
}

/**
 * How far along a job is, from 0 to 100, or null while it can't say (it
 * hasn't counted what there is to do yet).
 */
export function jobPercent(job: Pick<Job, 'done' | 'total' | 'state'>): number | null {
	if (job.state === 'done') return 100;
	if (!(job.total > 0)) return null;
	return Math.max(0, Math.min(100, Math.round((job.done / job.total) * 100)));
}

/** What a kind of job is called on the page. */
export function jobTitle(kind: string): string {
	switch (kind) {
		case 'library_scan':
			return 'Scanning the library folder';
		case 'backup':
			return 'Backing up';
		case 'backup_check':
			return 'Checking the backup';
		default:
			return 'Working';
	}
}

/** One line on where a running job is: what it is doing and how far. */
export function jobLine(job: Pick<Job, 'kind' | 'message' | 'done' | 'total' | 'state'>): string {
	const what = job.message?.trim() || jobTitle(job.kind);
	const percent = jobPercent(job);
	return percent === null || job.state !== 'running' ? `${what}…` : `${what}… ${percent}%`;
}

/** Why a job didn't finish, for the person who started it; null if it did or is still going. */
export function jobProblem(job: Pick<Job, 'state' | 'error'>): string | null {
	switch (job.state) {
		case 'failed':
			return job.error?.trim() || 'It failed. The server log has the details.';
		case 'cancelled':
			return 'Cancelled.';
		case 'interrupted':
			return 'Rollcall stopped while this was running. Start it again.';
		default:
			return null;
	}
}

/** What a scan of the library folder found, as a sentence. */
export function scanSummary(scan: LibraryScan): string {
	const models = `${scan.models_added} new ${scan.models_added === 1 ? 'model' : 'models'}`;
	const files = `${scan.files_added} new ${scan.files_added === 1 ? 'file' : 'files'}`;
	const gone = scan.files_removed
		? `; ${scan.files_removed} ${scan.files_removed === 1 ? 'file is' : 'files are'} gone from the folder`
		: '';
	const moved = scan.files_moved
		? `; ${scan.files_moved} ${scan.files_moved === 1 ? 'file was' : 'files were'} moved or renamed and kept ${scan.files_moved === 1 ? 'its' : 'their'} place`
		: '';
	return `Found ${models} and ${files}${moved}${gone}.`;
}
