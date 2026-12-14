// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import EmptyInventory from './EmptyInventory.svelte';

vi.mock('#lib/state/session.svelte.ts', () => ({ canWrite: () => true }));

describe('an empty inventory', () => {
	it('offers to add a spool or import a file', async () => {
		const onadd = vi.fn();
		const onimport = vi.fn();
		render(EmptyInventory, { narrowed: false, onadd, onimport });
		await fireEvent.click(screen.getByRole('button', { name: 'Import a file' }));
		expect(onimport).toHaveBeenCalledOnce();
		await fireEvent.click(screen.getByRole('button', { name: '+ Add spool' }));
		expect(onadd).toHaveBeenCalledOnce();
	});
});
