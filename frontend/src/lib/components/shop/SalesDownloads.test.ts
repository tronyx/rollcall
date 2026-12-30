// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import SalesDownloads from './SalesDownloads.svelte';

const link = (name: string) => screen.queryByRole('link', { name });

describe('the orders and payments to download', () => {
	it('starts with this year, and follows the dates', async () => {
		render(SalesDownloads);
		const y = new Date().getFullYear();
		expect(link('Orders CSV')?.getAttribute('href')).toBe(
			`/api/orders/export.csv?from=${y}-01-01&to=${y}-12-31`
		);
		await fireEvent.input(screen.getByLabelText('From'), { target: { value: '2026-03-01' } });
		await fireEvent.input(screen.getByLabelText('To'), { target: { value: '2026-03-31' } });
		expect(link('Payments CSV')?.getAttribute('href')).toBe(
			'/api/orders/payments.csv?from=2026-03-01&to=2026-03-31'
		);
	});

	it('offers nothing for dates that make no period', async () => {
		render(SalesDownloads);
		await fireEvent.input(screen.getByLabelText('From'), { target: { value: '2026-04-01' } });
		await fireEvent.input(screen.getByLabelText('To'), { target: { value: '2026-03-31' } });
		expect(screen.getByRole('alert').textContent).toContain('ends before it starts');
		expect(link('Orders CSV')).toBeNull();
	});
});
