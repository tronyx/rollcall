// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import EquipmentLowNotice from './EquipmentLowNotice.svelte';

describe('the running-low notice', () => {
	it('is not there when nothing is low', () => {
		const { container } = render(EquipmentLowNotice, { count: 0 });
		expect(container.textContent?.trim()).toBe('');
	});

	it('counts what is low and toggles showing only those', async () => {
		const props = $state({ count: 2, low: false });
		render(EquipmentLowNotice, { props });
		const toggle = screen.getByRole('button', { name: /2 items running low/ });
		expect(toggle.getAttribute('aria-pressed')).toBe('false');
		expect(toggle.textContent).toContain('Show only these');

		await fireEvent.click(toggle);
		expect(props.low).toBe(true);
		const on = screen.getByRole('button', { name: /Showing the 2 items running low/ });
		expect(on.getAttribute('aria-pressed')).toBe('true');
		expect(on.textContent).toContain('Show all');

		await fireEvent.click(on);
		expect(props.low).toBe(false);
	});

	it('says one item, and stays to turn the filter off once nothing is low', async () => {
		const props = $state({ count: 1, low: false });
		render(EquipmentLowNotice, { props });
		expect(screen.getByRole('button', { name: /\b1 item running low/ })).toBeTruthy();
		props.low = true;
		props.count = 0;
		await Promise.resolve();
		const off = await screen.findByRole('button', { name: /Nothing here is running low/ });
		await fireEvent.click(off);
		expect(props.low).toBe(false);
	});
});
