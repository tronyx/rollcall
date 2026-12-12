// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import ShopMenu from './ShopMenu.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn() }));

describe('ShopMenu', () => {
	it('lists the shop pages, with the one open marked', () => {
		render(ShopMenu, { route: '/shop/orders/[id]' });
		const nav = screen.getByRole('navigation', { name: 'Shop' });
		const names = [...nav.querySelectorAll('a')].map((a) => a.textContent?.trim());
		expect(names).toEqual([
			'Orders',
			'Customers',
			'Sales report',
			'Price calculator',
			'Shop settings'
		]);
		expect(screen.getByRole('link', { name: 'Orders' }).getAttribute('aria-current')).toBe('page');
		expect(screen.getByRole('link', { name: 'Customers' }).getAttribute('aria-current')).toBeNull();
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

	it('is a picker on a phone, set to the page open', () => {
		render(ShopMenu, { route: '/shop/pricing' });
		const pick = screen.getByRole('combobox', { name: 'Shop page' }) as HTMLSelectElement;
		expect(pick.value).toBe('/shop/pricing');
	});
});
