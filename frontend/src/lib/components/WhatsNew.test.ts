// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { entryIds, parseChangelog } from '#lib/util/changelog.ts';
import { SEEN_KEY, showChangelog, whatsNew } from '#lib/state/whatsNew.svelte.ts';
import WhatsNew from './WhatsNew.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const SAMPLE = `# Changelog

## Unreleased

### Added

- Entry A here.
- Entry B here.

## 0.4.0 (beta), 2026-12-11

A release.

### Fixed

- Entry C here.
`;
const [A, B, C] = entryIds(parseChangelog(SAMPLE));

function seen(): string[] | null {
	const raw = localStorage.getItem(SEEN_KEY);
	return raw === null ? null : JSON.parse(raw);
}

async function open(load: () => Promise<string> = async () => SAMPLE) {
	const view = render(WhatsNew, { load });
	// The changelog loads, then the window decides.
	await vi.waitFor(() => expect(whatsNew.loaded).toBe(true));
	await tick();
	return view;
}

beforeEach(() => {
	localStorage.clear();
	sessionStorage.clear();
	whatsNew.seenHere = [];
	document.querySelectorAll('dialog.other').forEach((d) => d.remove());
	whatsNew.open = false;
	whatsNew.mode = 'new';
	whatsNew.loaded = false;
});
afterEach(() => {
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

describe('WhatsNew', () => {
	it('first run marks everything seen and stays closed', async () => {
		await open();
		expect(screen.queryByRole('heading', { name: "What's new" })).toBeNull();
		expect(seen()).toEqual([A, B, C]);
	});

	it('shows only unseen entries', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A, C]));
		await open();
		expect(screen.getByRole('heading', { name: "What's new" })).toBeTruthy();
		expect(screen.getByText('Entry B here.')).toBeTruthy();
		expect(screen.queryByText('Entry A here.')).toBeNull();
		expect(screen.queryByText('Entry C here.')).toBeNull();
	});

	it('Got it marks them seen', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A, C]));
		const view = await open();
		await fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
		expect(whatsNew.open).toBe(false);
		expect(seen()?.sort()).toEqual([A, B, C].sort());
		view.unmount();
		whatsNew.loaded = false;
		await open();
		expect(whatsNew.open).toBe(false);
	});

	it('closing with Escape also marks them seen', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A]));
		await open();
		document.querySelector('dialog')!.close();
		await tick();
		expect(whatsNew.open).toBe(false);
		expect(seen()).toEqual([A, B, C]);
	});

	it('nothing new stays closed', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A, B, C]));
		await open();
		expect(whatsNew.open).toBe(false);
	});

	it('showChangelog opens everything', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A, B, C]));
		await open();
		showChangelog();
		await tick();
		expect(screen.getByRole('heading', { name: 'Changelog' })).toBeTruthy();
		for (const text of ['Entry A here.', 'Entry B here.', 'Entry C here.', 'A release.'])
			expect(screen.getByText(text)).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Unreleased' })).toBeTruthy();
		expect(screen.getByRole('heading', { name: '0.4.0 (beta), 2026-12-11' })).toBeTruthy();
		expect(screen.getByRole('link', { name: 'on GitHub' }).getAttribute('href')).toBe(
			'https://github.com/tronyx/rollcall/blob/develop/CHANGELOG.md'
		);
	});

	it('shows html-looking text as text', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([]));
		await open(async () => '## Unreleased\n\n### Added\n\n- Uses <b>tags</b> &amp; more\n');
		expect(screen.getByText('Uses <b>tags</b> &amp; more')).toBeTruthy();
		expect(document.querySelector('dialog b')).toBeNull();
	});

	it('a version named twice still shows', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([]));
		await open(
			async () =>
				'## Unreleased\n\n### Added\n\n- First.\n\n## Unreleased\n\n### Added\n\n- Second.\n'
		);
		expect(screen.getByText('First.')).toBeTruthy();
		expect(screen.getByText('Second.')).toBeTruthy();
	});

	it('a paragraph in a group shows without a bullet', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([]));
		await open(async () => '## Unreleased\n\n### Added\n\n- One.\n\nA note.\n');
		expect(screen.getByText('A note.').closest('li')!.className).toContain('list-none');
		expect(screen.getByText('One.').closest('li')!.className).not.toContain('list-none');
	});

	it('a list without a heading shows without one', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([]));
		await open(async () => '## Unreleased\n\n- Loose.\n\n### Added\n\n- Named.\n');
		expect(screen.getByText('Loose.')).toBeTruthy();
		expect(screen.getAllByRole('heading', { level: 4 }).map((h) => h.textContent?.trim())).toEqual([
			'Added'
		]);
	});

	it('storage refused: stays closed', async () => {
		vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
			throw new Error('refused');
		});
		await open();
		expect(whatsNew.open).toBe(false);
	});

	it('changelog fails to load: stays closed', async () => {
		render(WhatsNew, { load: () => Promise.reject(new Error('offline')) });
		await new Promise((r) => setTimeout(r, 10));
		expect(whatsNew.open).toBe(false);
		expect(seen()).toBeNull();
	});

	it('on GitHub links to main when nothing is unreleased', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([]));
		await open(async () => '## Unreleased\n\n## 0.4.0\n\n### Fixed\n\n- A fix.\n');
		expect(screen.getByRole('link', { name: 'on GitHub' }).getAttribute('href')).toBe(
			'https://github.com/tronyx/rollcall/blob/main/CHANGELOG.md'
		);
	});

	it('keeps the ids it saw before', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify(['0ld0ld00', A]));
		await open();
		await fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
		expect(seen()).toEqual(['0ld0ld00', A, B, C]);
	});

	it('Changelog says when it could not load, and tries again', async () => {
		let fail = true;
		render(WhatsNew, {
			load: async () => {
				if (fail) throw new Error('offline');
				return SAMPLE;
			}
		});
		await vi.waitFor(() => expect(whatsNew.loaded).toBe(true));
		showChangelog();
		await vi.waitFor(() => expect(screen.getByText("Couldn't load the changelog.")).toBeTruthy());
		fail = false;
		await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
		await vi.waitFor(() => expect(screen.getByText('Entry C here.')).toBeTruthy());
	});

	it('saving refused: kept for this tab and the session', async () => {
		const local = {
			getItem: () => JSON.stringify([A]),
			setItem: () => {
				throw new Error('full');
			}
		};
		vi.stubGlobal('localStorage', local);
		const view = await open();
		await fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
		expect(JSON.parse(sessionStorage.getItem(SEEN_KEY)!)).toEqual([A, B, C]);
		view.unmount();
		whatsNew.loaded = false;
		await open();
		expect(whatsNew.open).toBe(false);
		// With the session refused too, this tab still remembers.
		sessionStorage.clear();
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('full');
		});
		whatsNew.loaded = false;
		await open();
		expect(whatsNew.open).toBe(false);
	});

	it('waits for an open dialog to close', async () => {
		localStorage.setItem(SEEN_KEY, JSON.stringify([A, C]));
		const other = document.createElement('dialog');
		other.className = 'other';
		other.setAttribute('open', '');
		document.body.append(other);
		await open();
		expect(whatsNew.open).toBe(false);
		other.removeAttribute('open');
		await vi.waitFor(() => expect(whatsNew.open).toBe(true));
		expect(screen.getByText('Entry B here.')).toBeTruthy();
	});
});
