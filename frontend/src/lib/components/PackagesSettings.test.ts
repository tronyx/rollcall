// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import PackagesSettings from './PackagesSettings.svelte';

afterEach(() => vi.unstubAllGlobals());

describe('package sizes', () => {
	it('adds a flat mailer, listed by name', async () => {
		const box = { id: 'p1', name: 'Small box', length_in: 8, width_in: 6, height_in: 4 };
		const asked = fakeServer((a) =>
			a.method === 'GET' ? [{ ...box, weight_oz: 3 }] : { id: 'p2', ...(a.body as object) }
		);
		render(PackagesSettings);
		expect(await screen.findByText('8 × 6 × 4 in, 3 oz empty')).toBeTruthy();
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Add package size' }));
		await user.type(screen.getByLabelText('Name *'), 'Mailer');
		await user.type(screen.getByLabelText('Length (in) *'), '9');
		await user.type(screen.getByLabelText('Width (in) *'), '6.5');
		await user.click(screen.getByRole('button', { name: 'Add package' }));
		expect(await screen.findByText('9 × 6.5 in')).toBeTruthy();
		expect(asked.at(-1)!.body).toEqual({
			name: 'Mailer',
			length_in: 9,
			width_in: 6.5,
			height_in: null,
			weight_oz: 0
		});
		const names = screen.getAllByRole('listitem').map((l) => l.textContent?.trim());
		expect(names[0]).toMatch(/^Mailer/);
	});
});
