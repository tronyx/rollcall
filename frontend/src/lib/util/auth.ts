/**
 * Where to go after signing in: a path on this site, never another site.
 * `home` is the app's own front page, which includes any base path.
 */
export function safeNext(next: string | null, home = '/'): string {
	return next && next.startsWith('/') && !next.startsWith('//') && !next.startsWith('/\\')
		? next
		: home;
}
