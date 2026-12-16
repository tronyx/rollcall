// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import ColorScanButton from './ColorScanButton.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('Scan color', () => {
	it('is only offered where there is a camera', () => {
		vi.stubGlobal('navigator', { ...navigator, mediaDevices: undefined });
		render(ColorScanButton, { onpick: () => {} });
		expect(screen.queryByRole('button', { name: 'Scan color' })).toBeNull();
	});

	it('turns the camera off when closed', async () => {
		const track = { stop: vi.fn() };
		const stream = { getTracks: () => [track] } as unknown as MediaStream;
		vi.stubGlobal('navigator', {
			...navigator,
			mediaDevices: { getUserMedia: vi.fn(async () => stream) }
		});
		vi.stubGlobal('isSecureContext', true);
		vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
		// jsdom has no canvas: the sampling just waits.
		vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
		render(ColorScanButton, { onpick: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		expect(await screen.findByText(/approximate/)).toBeTruthy();
		await waitFor(() => expect(navigator.mediaDevices.getUserMedia).toHaveBeenCalled());
		await fireEvent.click(screen.getByRole('button', { name: 'Close', hidden: true }));
		expect(track.stop).toHaveBeenCalled();
	});
});
