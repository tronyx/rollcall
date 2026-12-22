// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import LoadFailed from './LoadFailed.svelte';
import { install } from '#lib/state/install.svelte.ts';

describe('LoadFailed', () => {
	it('shows the update notice and lets a dialog close again', () => {
		install.partFailed = false;
		install.updateReady = false;
		const onfail = vi.fn();
		render(LoadFailed, { onfail });
		expect(onfail).toHaveBeenCalledOnce();
		expect(install.partFailed).toBe(true);
		expect(install.updateReady).toBe(true);
		expect(screen.queryByRole('alert')).toBeNull();
	});

	it('says so in place of a section', () => {
		render(LoadFailed, { inline: true });
		expect(screen.getByRole('alert').textContent).toMatch(/couldn't load/);
	});
});
