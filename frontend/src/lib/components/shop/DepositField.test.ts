// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { expect, it } from 'vitest';
import type { NewOrder } from '#lib/api/types.ts';
import { depositOn } from '#lib/util/orders.ts';
import DepositField from './DepositField.svelte';

it('asks for a percent or an amount, or nothing', async () => {
	let deposit: NewOrder['deposit'] = null;
	render(DepositField, {
		currency: 'usd',
		get deposit() {
			return deposit;
		},
		set deposit(v) {
			deposit = v;
		}
	});
	const user = userEvent.setup();
	const amount = screen.getByLabelText('Deposit') as HTMLInputElement;
	await user.type(amount, '12.5');
	expect(deposit).toEqual({ pct: 12.5 });
	await user.selectOptions(screen.getByLabelText('Deposit is'), 'USD');
	expect(deposit).toEqual({ fixed: 12.5 });
	await user.clear(amount);
	expect(deposit).toBeNull();
	await user.type(amount, '20');
	expect(deposit).toEqual({ fixed: 20 });
});

it('comes to at most the order', () => {
	expect(depositOn({ pct: 50 }, 35.01)).toBe(17.51);
	expect(depositOn({ fixed: 50 }, 35)).toBe(35);
	expect(depositOn(null, 35)).toBe(0);
});
