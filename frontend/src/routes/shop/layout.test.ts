// @vitest-environment jsdom
import { render } from '@testing-library/svelte';
import { createRawSnippet, flushSync } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import { prefs } from '#lib/state/prefs.svelte.ts';
import Layout from './+layout.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/state', () => ({ page: { route: { id: '/shop/orders' } } }));

describe('the Shop layout', () => {
	it("keeps the page when the orders setting arrives, so it isn't loaded twice or its edits lost", () => {
		prefs.orders = false;
		let mounts = 0;
		const children = createRawSnippet(() => ({
			render: () => '<p>page</p>',
			setup: () => {
				mounts += 1;
			}
		}));
		const { container } = render(Layout, { children });
		prefs.orders = true;
		flushSync();
		expect(container.querySelector('nav[aria-label="Shop"]')).toBeTruthy();
		prefs.orders = false;
		flushSync();
		expect(mounts).toBe(1);
	});
});
