// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import { prefs } from '#lib/state/prefs.svelte.ts';
import ShopMenu from './ShopMenu.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn() }));

describe('ShopMenu', () => {
	it('lists the shop pages, with the one open marked', () => {
		render(ShopMenu, { route: '/shop/orders/[id]' });
		const nav = screen.getByRole('navigation', { name: 'Shop' });
		const names = [...nav.querySelectorAll('a')].map((a) => a.textContent?.trim());
		expect(names).toEqual([
			'Orders',
			'Customers',
			'Products',
			'Sales report',
			'Price calculator',
			'Shop settings'
		]);
		expect(screen.getByRole('link', { name: 'Orders' }).getAttribute('aria-current')).toBe('page');
		expect(screen.getByRole('link', { name: 'Customers' }).getAttribute('aria-current')).toBeNull();
	});

	it("marks Customers on a customer's own page", () => {
		render(ShopMenu, { route: '/shop/customers/[id]' });
		expect(screen.getByRole('link', { name: 'Customers' }).getAttribute('aria-current')).toBe(
			'page'
		);
	});

	it('takes you to Settings for the shop setup', () => {
		render(ShopMenu, { route: '/shop/sales' });
		expect(screen.getByRole('link', { name: 'Shop settings' }).getAttribute('href')).toBe(
			'/settings#orders'
		);
		expect(screen.getByRole('link', { name: 'Sales report' }).getAttribute('aria-current')).toBe(
			'page'
		);
	});

	it("says whose shop it is for someone working in another's", () => {
		prefs.shop = { owner_id: 'u1', owner_name: 'alice', role: 'staff' };
		render(ShopMenu, { route: '/shop/orders' });
		expect(screen.getByText("alice's shop")).toBeTruthy();
		expect(screen.getByText('Staff')).toBeTruthy();
		prefs.shop = null;
	});

	it('is a picker on a phone, set to the page open', () => {
		render(ShopMenu, { route: '/shop/pricing' });
		const pick = screen.getByRole('combobox', { name: 'Shop page' }) as HTMLSelectElement;
		expect(pick.value).toBe('/shop/pricing');
	});
});
