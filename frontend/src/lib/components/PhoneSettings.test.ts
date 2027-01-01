// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import PhoneSettings from './PhoneSettings.svelte';

afterEach(() => vi.unstubAllGlobals());

describe('Settings › Use on your phone', () => {
	it('shows the address and its code, and the other addresses', async () => {
		const asked = fakeServer(() => ({
			network: true,
			addresses: ['http://192.168.1.20:8080/', 'http://10.0.0.5:8080/']
		}));
		render(PhoneSettings);
		expect(await screen.findByText('http://192.168.1.20:8080/')).toBeTruthy();
		expect(screen.getByRole('img', { name: 'QR code for http://192.168.1.20:8080/' })).toBeTruthy();
		expect(screen.getByText('http://10.0.0.5:8080/')).toBeTruthy();
		expect(screen.getByText(/on and awake/)).toBeTruthy();
		expect(asked.map((a) => a.path)).toEqual(['/phone']);
	});

	it('says how to turn it on when only this PC can open Rollcall', async () => {
		fakeServer(() => ({ network: false, addresses: [] }));
		render(PhoneSettings);
		expect(await screen.findByText('Only this PC can open Rollcall now.')).toBeTruthy();
		expect(screen.queryByRole('img', { name: /QR code/ })).toBeNull();
	});

	it('says when this PC has no network, and when Rollcall refuses', async () => {
		fakeServer(() => ({ network: true, addresses: [] }));
		const { unmount } = render(PhoneSettings);
		expect(await screen.findByText("This PC isn't on a home network.")).toBeTruthy();
		unmount();
		fakeServer(() => refusal(404, 'not_found', 'the page for phones not found'));
		render(PhoneSettings);
		expect(await screen.findByText('the page for phones not found')).toBeTruthy();
	});
});
