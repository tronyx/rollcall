// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import LoadMore from './LoadMore.svelte';

/** A stand-in for the browser watching the end of the list come into view. */
function watching() {
	const seen: { show: (visible?: boolean) => void; gone: boolean }[] = [];
	vi.stubGlobal(
		'IntersectionObserver',
		class {
			#me = { show: (_visible?: boolean) => {}, gone: false };
			constructor(fn: (entries: { isIntersecting: boolean }[]) => void) {
				this.#me.show = (visible = true) => fn([{ isIntersecting: visible }]);
				seen.push(this.#me);
			}
			observe() {}
			disconnect() {
				this.#me.gone = true;
			}
		}
	);
	return seen;
}

const props = (over: Record<string, unknown> = {}) => ({
	shown: 60,
	total: 1234 as number | null,
	noun: 'spools',
	loading: false,
	error: null as string | null,
	onmore: vi.fn(),
	...over
});

afterEach(() => vi.unstubAllGlobals());

describe('the end of a paged list', () => {
	it('says how many are showing, of how many when the server said', async () => {
		const { rerender } = render(LoadMore, props());
		expect(screen.getByText(/Showing 60 of 1,234\s+spools/)).toBeTruthy();
		await rerender(props({ total: null }));
		expect(screen.getByText(/Showing 60\s+spools/)).toBeTruthy();
	});

	it('loads the next page from the button, which waits while a page is loading', async () => {
		const p = props();
		const { rerender } = render(LoadMore, p);
		await fireEvent.click(screen.getByRole('button', { name: 'Load more' }));
		expect(p.onmore).toHaveBeenCalledOnce();

		await rerender({ ...p, loading: true });
		expect(screen.getByRole('button', { name: 'Loading…' })).toHaveProperty('disabled', true);
	});

	it('loads the next page by itself when the end comes near the screen', () => {
		const seen = watching();
		const p = props();
		render(LoadMore, p);
		expect(seen).toHaveLength(1);
		seen[0].show(false);
		expect(p.onmore).not.toHaveBeenCalled();
		seen[0].show();
		expect(p.onmore).toHaveBeenCalledOnce();
	});

	it('looks again after each page, in case the end is still in sight', async () => {
		const seen = watching();
		const p = props();
		const { rerender } = render(LoadMore, p);
		await rerender({ ...p, shown: 120 });
		expect(seen).toHaveLength(2);
		expect(seen[0].gone).toBe(true);
		seen[1].show();
		expect(p.onmore).toHaveBeenCalledOnce();
	});

	it('stops loading by itself after a failure, and shows why; the button still tries', async () => {
		const seen = watching();
		const p = props({ error: 'Could not load more spools.' });
		render(LoadMore, p);
		expect(screen.getByText('Could not load more spools.')).toBeTruthy();
		seen[0].show();
		expect(p.onmore).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole('button', { name: 'Load more' }));
		expect(p.onmore).toHaveBeenCalledOnce();
	});

	it('stops watching when it leaves the page', () => {
		const seen = watching();
		const { unmount } = render(LoadMore, props());
		unmount();
		expect(seen[0].gone).toBe(true);
	});
});
