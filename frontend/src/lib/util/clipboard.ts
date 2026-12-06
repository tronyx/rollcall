// Copies text to the clipboard. The Clipboard API only exists on HTTPS pages
// and localhost, so a Rollcall opened over plain HTTP on the network falls
// back to selecting a hidden text box and the browser's copy command.

/** Copies `text`; true when the browser said it did. */
export async function copyText(text: string): Promise<boolean> {
	if (window.isSecureContext && navigator.clipboard?.writeText) {
		try {
			await navigator.clipboard.writeText(text);
			return true;
		} catch {
			// Fall through to the old way, e.g. when permission is refused.
		}
	}
	return copyBySelecting(text);
}

function copyBySelecting(text: string): boolean {
	const box = document.createElement('textarea');
	box.value = text;
	box.setAttribute('readonly', '');
	box.style.position = 'fixed';
	box.style.top = '0';
	box.style.left = '0';
	box.style.opacity = '0';
	// Inside an open modal dialog, only its own elements can take focus.
	const host = document.activeElement?.closest('dialog[open]') ?? document.body;
	host.appendChild(box);
	const before = document.activeElement as HTMLElement | null;
	box.focus();
	box.select();
	box.setSelectionRange(0, text.length);
	let ok: boolean;
	try {
		ok = document.execCommand('copy');
	} catch {
		ok = false;
	}
	box.remove();
	before?.focus?.();
	return ok;
}
