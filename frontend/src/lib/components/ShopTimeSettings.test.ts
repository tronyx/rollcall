// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { expect, it } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import ShopTimeSettings from './ShopTimeSettings.svelte';

it('changes your hourly rate, and takes it away when emptied', async () => {
	const asked = fakeServer(({ method, body }) =>
		method === 'PUT' ? (body as object) : { labor_per_hour: 20 }
	);
	render(ShopTimeSettings, {});
	const rate = screen.getByLabelText('Per hour (USD)') as HTMLInputElement;
	await waitFor(() => expect(rate.value).toBe('20'));
	const user = userEvent.setup();
	await user.clear(rate);
	await user.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByText('Saved.')).toBeTruthy();
	expect(asked.at(-1)?.body).toEqual({ labor_per_hour: null });
});
