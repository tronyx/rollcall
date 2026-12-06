import type { User } from '#lib/api/types.ts';
import { mayWrite } from '#lib/util/auth.ts';

/** The signed-in account, set by the root layout and the login page. */
export const session = $state<{ user: User | null }>({ user: null });

/**
 * Whether the signed-in account may change things. A view-only account
 * (role `viewer`) may not: the server refuses every change it tries, so
 * pages ask here before offering one.
 *
 * This is the one place that decides it. Markup that only needs hiding
 * takes the `data-write` attribute instead, which the stylesheet hides
 * for a view-only account (see `app.css`).
 */
export function canWrite(): boolean {
	return mayWrite(session.user);
}

/** Whether the signed-in account is view only. */
export function viewOnly(): boolean {
	return !!session.user && !mayWrite(session.user);
}

/**
 * Whether the signed-in account may change this spool or location: never
 * for a view-only account, otherwise unless it is shared to view only.
 */
export function canEdit(item: { access: string } | null | undefined): boolean {
	return canWrite() && item?.access !== 'view';
}

/** Whether this spool or location belongs to an account that may change it. */
export function ownsAndWrites(item: { access: string } | null | undefined): boolean {
	return canWrite() && item?.access === 'owner';
}
