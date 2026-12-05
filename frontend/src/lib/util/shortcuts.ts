// Keyboard shortcuts: single keys that never fire while you type.

/** Whether a key press belongs to a field, or has a modifier, so isn't a shortcut. */
export function typing(e: KeyboardEvent): boolean {
	if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return true;
	const t = e.target as HTMLElement | null;
	if (!t || typeof t.closest !== 'function') return false;
	return !!t.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"]');
}

/** The pages `g` then a key goes to. */
export const GO_TO = {
	s: '/',
	e: '/equipment',
	p: '/prints',
	m: '/models',
	u: '/stats',
	a: '/activity',
	w: '/wall',
	l: '/labels',
	t: '/settings'
} as const;

/** Every shortcut, for the `?` help. */
export const SHORTCUTS: { keys: string; what: string; where?: string }[] = [
	{ keys: '/', what: 'Search' },
	{ keys: 'g s', what: 'Go to your spools' },
	{ keys: 'g e', what: 'Go to printers and equipment' },
	{ keys: 'g p', what: 'Go to prints' },
	{ keys: 'g m', what: 'Go to models' },
	{ keys: 'g u', what: 'Go to stats (usage)' },
	{ keys: 'g a', what: 'Go to activity' },
	{ keys: 'g w', what: 'Go to the printers wall view' },
	{ keys: 'g l', what: 'Go to labels' },
	{ keys: 'g t', what: 'Go to settings' },
	{ keys: 'n', what: 'Add a spool', where: 'Your spools' },
	{ keys: 'v', what: 'Switch between cards and list', where: 'Your spools' },
	{ keys: 'w', what: 'Weigh', where: 'A spool' },
	{ keys: 'p', what: 'Log a print', where: 'A spool' },
	{ keys: 'r', what: 'Set remaining', where: 'A spool' },
	{ keys: 'Esc', what: 'Close a form or dialog' },
	{ keys: '?', what: 'Show these shortcuts' }
];
