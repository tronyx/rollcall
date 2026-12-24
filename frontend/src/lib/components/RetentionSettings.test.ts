// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RetentionSettings as Saved } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import RetentionSettings from './RetentionSettings.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
});

describe('Settings › Data kept', () => {
	it('keeps everything until a limit is picked, then saves both', async () => {
		let saved: Saved = { activity_keep_days: null, humidity_full_days: null };
		const asked = fakeServer((a) => {
			if (a.method === 'PUT') saved = a.body as Saved;
			return saved;
		});
		const confirm = vi.fn(() => true);
		vi.stubGlobal('confirm', confirm);
		render(RetentionSettings);
		const activity = (await screen.findByLabelText('Activity')) as HTMLSelectElement;
		const humidity = screen.getByLabelText('Humidity readings in full') as HTMLSelectElement;
		expect(screen.getByText('Every entry is kept.')).toBeTruthy();
		expect(screen.getByText('Every reading is kept.')).toBeTruthy();
		const save = screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement;
		expect(save.disabled).toBe(true);

		await fireEvent.change(humidity, { target: { value: '90' } });
		expect(screen.getByText(/older than 3 months are thinned/)).toBeTruthy();
		expect(save.disabled).toBe(false);
		await fireEvent.click(save);
		expect(await screen.findByText('Saved.')).toBeTruthy();
		const put = asked.find((a) => a.method === 'PUT');
		expect(put?.path).toBe('/admin/retention');
		expect(put?.body).toEqual({ activity_keep_days: null, humidity_full_days: 90 });
		expect(activity.value).toBe('');
		// A shorter limit deletes, so it asks first.
		expect(confirm).toHaveBeenCalledOnce();
	});

	it("asks before a shorter limit, and doesn't save when told no", async () => {
		const asked = fakeServer(() => ({ activity_keep_days: 365, humidity_full_days: null }));
		const confirm = vi.fn(() => false);
		vi.stubGlobal('confirm', confirm);
		render(RetentionSettings);
		const activity = (await screen.findByLabelText('Activity')) as HTMLSelectElement;
		const save = screen.getByRole('button', { name: 'Save' });
		await fireEvent.change(activity, { target: { value: '90' } });
		await fireEvent.click(save);
		expect(confirm).toHaveBeenCalledOnce();
		expect(asked.some((a) => a.method === 'PUT')).toBe(false);
		// A longer one deletes nothing more, so it just saves.
		await fireEvent.change(activity, { target: { value: '730' } });
		await fireEvent.click(save);
		expect(confirm).toHaveBeenCalledOnce();
		expect(asked.some((a) => a.method === 'PUT')).toBe(true);
	});

	it('shows a number of days saved through the API', async () => {
		fakeServer(() => ({ activity_keep_days: 45, humidity_full_days: 1825 }));
		render(RetentionSettings);
		const activity = (await screen.findByLabelText('Activity')) as HTMLSelectElement;
		expect(activity.selectedOptions[0].textContent).toBe('45 days');
		expect(screen.getByText(/older than 45 days are deleted/)).toBeTruthy();
		expect(screen.getByText(/older than 5 years are thinned/)).toBeTruthy();
	});
});
