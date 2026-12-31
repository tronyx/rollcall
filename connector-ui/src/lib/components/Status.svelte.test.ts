// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import Status from './Status.svelte';

const at = (iso: string) =>
	new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

describe('Status', () => {
	it('says since when it is connected, in the browser’s locale', () => {
		render(Status, { status: { state: 'connected', since: '2026-12-27T09:30:00Z' } });
		expect(
			screen.getByText(`Connected to Rollcall since ${at('2026-12-27T09:30:00Z')}.`)
		).toBeTruthy();
	});

	it('says why it is waiting and when it tries again', () => {
		render(Status, {
			status: {
				state: 'waiting',
				until: '2026-12-27T09:31:00Z',
				reason: "The Rollcall Connector couldn't reach Rollcall."
			}
		});
		expect(screen.getByText("The Rollcall Connector couldn't reach Rollcall.")).toBeTruthy();
		expect(screen.getByText(`It tries again at ${at('2026-12-27T09:31:00Z')}.`)).toBeTruthy();
	});

	it('says a removed Rollcall Connector has to be paired again', () => {
		render(Status, { status: { state: 'removed' } });
		expect(
			screen.getByText('This Rollcall Connector was removed from Rollcall. Pair it again.')
		).toBeTruthy();
	});

	it('says a Rollcall Connector that is too old needs an update', () => {
		render(Status, { status: { state: 'needs_update' } });
		expect(
			screen.getByText('This Rollcall Connector needs an update. Pull the new image.')
		).toBeTruthy();
	});

	it('says when it is connecting, and when it is not paired', () => {
		const { unmount } = render(Status, { status: { state: 'connecting' } });
		expect(screen.getByText('Connecting to Rollcall.')).toBeTruthy();
		unmount();
		render(Status, { status: { state: 'unpaired' } });
		expect(screen.getByText('Not paired with Rollcall yet.')).toBeTruthy();
	});
});
