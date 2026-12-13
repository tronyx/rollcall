// @vitest-environment jsdom
// The selling pages moved under /shop. Their old addresses, in bookmarks,
// links and the browser's history, still lead to them, with the query kept.
import { describe, expect, it, vi } from 'vitest';

vi.mock('$app/paths', () => ({
	resolve: (p: string, params?: Record<string, string>) =>
		p.replace(/\[(\w+)\]/g, (_, k: string) => params?.[k] ?? '')
}));

type Load = (e: { url: URL; params: Record<string, string> }) => unknown;

async function whereTo(file: Promise<{ load: unknown }>, path: string, params = {}) {
	const { load } = await file;
	try {
		(load as Load)({ url: new URL(`http://rollcall.test${path}`), params });
	} catch (e) {
		const r = e as { status: number; location: string };
		if (r.status === undefined) throw e;
		return `${r.status} ${r.location}`;
	}
	return 'no redirect';
}

describe('the old selling addresses', () => {
	const id = '0198c2d0-0000-7000-8000-000000000001';
	it.each([
		[import('./orders/+page.ts'), '/orders?view=quotes', {}, '308 /shop/orders?view=quotes'],
		[import('./orders/[id]/+page.ts'), `/orders/${id}`, { id }, `308 /shop/orders/${id}`],
		[
			import('./orders/[id]/invoice/+page.ts'),
			`/orders/${id}/invoice?kind=quote`,
			{ id },
			`308 /shop/orders/${id}/invoice?kind=quote`
		],
		[import('./orders/sales/+page.ts'), '/orders/sales', {}, '308 /shop/sales'],
		[import('./customers/+page.ts'), '/customers?q=sam', {}, '308 /shop/customers?q=sam'],
		[import('./calculator/+page.ts'), '/calculator?model=7', {}, '308 /shop/pricing?model=7'],
		[import('./shop/+page.ts'), '/shop', {}, '308 /shop/orders']
	])('%#: %s leads to the new page', async (file, path, params, expected) => {
		expect(await whereTo(file, path as string, params)).toBe(expected);
	});
});
