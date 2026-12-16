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

	const camera = () => {
		const track = { stop: vi.fn() };
		return { track, stream: { getTracks: () => [track] } as unknown as MediaStream };
	};

	// A camera whose streams arrive when `resolve` is called, one per opening.
	function stubCamera(canvas: 'red' | 'none' = 'red') {
		const pending: ((s: MediaStream) => void)[] = [];
		const getUserMedia = vi.fn(() => new Promise<MediaStream>((r) => pending.push(r)));
		vi.stubGlobal('navigator', { ...navigator, mediaDevices: { getUserMedia } });
		vi.stubGlobal('isSecureContext', true);
		vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
		vi.spyOn(HTMLVideoElement.prototype, 'videoWidth', 'get').mockReturnValue(40);
		vi.spyOn(HTMLVideoElement.prototype, 'videoHeight', 'get').mockReturnValue(30);
		// jsdom has no canvas: a red picture, or none at all.
		const ctx = {
			drawImage: vi.fn(),
			getImageData: (_x: number, _y: number, w: number, h: number) => ({
				data: new Uint8ClampedArray(w * h * 4).map((_, i) => (i % 4 === 0 || i % 4 === 3 ? 255 : 0))
			})
		} as unknown as CanvasRenderingContext2D;
		vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
			(canvas === 'red' ? ctx : null) as never
		);
		return { getUserMedia, resolve: (s: MediaStream) => pending.shift()!(s) };
	}

	const close = () => fireEvent.click(screen.getByRole('button', { name: 'Close', hidden: true }));

	it('shows the color in the square, hands it over, and turns the camera off', async () => {
		const cam = stubCamera();
		const { track, stream } = camera();
		const onpick = vi.fn();
		render(ColorScanButton, { onpick });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		cam.resolve(stream);
		expect(await screen.findByText('#FF0000')).toBeTruthy();
		expect(screen.getByText(/approximate/)).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Use this color', hidden: true }));
		expect(onpick).toHaveBeenCalledWith('#FF0000');
		expect(track.stop).toHaveBeenCalled();
	});

	it('turns the camera off when closed', async () => {
		const cam = stubCamera();
		const { track, stream } = camera();
		render(ColorScanButton, { onpick: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		cam.resolve(stream);
		await screen.findByText('#FF0000');
		await close();
		expect(track.stop).toHaveBeenCalled();
	});

	it('turns the camera off when the form goes away', async () => {
		const cam = stubCamera();
		const { track, stream } = camera();
		const { unmount } = render(ColorScanButton, { onpick: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		cam.resolve(stream);
		await screen.findByText('#FF0000');
		unmount();
		expect(track.stop).toHaveBeenCalled();
	});

	it('turns off a camera that arrives after it was closed and opened again', async () => {
		const cam = stubCamera();
		const first = camera();
		const second = camera();
		render(ColorScanButton, { onpick: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		await close();
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		cam.resolve(first.stream);
		await waitFor(() => expect(first.track.stop).toHaveBeenCalled());
		cam.resolve(second.stream);
		await screen.findByText('#FF0000');
		expect(second.track.stop).not.toHaveBeenCalled();
		await close();
		expect(second.track.stop).toHaveBeenCalled();
	});

	it("says so when it can't read the picture", async () => {
		const cam = stubCamera('none');
		render(ColorScanButton, { onpick: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Scan color' }));
		cam.resolve(camera().stream);
		expect(await screen.findByText("Couldn't read the camera's picture.")).toBeTruthy();
	});
});
