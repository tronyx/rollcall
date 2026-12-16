/** Whether a camera can be asked for here: it needs HTTPS (or localhost). */
export function cameraAvailable(): boolean {
	return (
		typeof navigator !== 'undefined' &&
		!!navigator.mediaDevices?.getUserMedia &&
		(typeof window === 'undefined' || window.isSecureContext)
	);
}

/** The phone's back camera, or the only one there is. */
export function openRearCamera(): Promise<MediaStream> {
	return navigator.mediaDevices.getUserMedia({
		video: { facingMode: 'environment', width: { ideal: 1280 } },
		audio: false
	});
}

/** Turns the camera off. */
export function stopCamera(stream: MediaStream | null): void {
	stream?.getTracks().forEach((t) => t.stop());
}

/** A plain message for a camera that wouldn't start. */
export function cameraError(e: unknown): string {
	const name = (e as { name?: string })?.name;
	return name === 'NotAllowedError'
		? 'Rollcall needs permission to use the camera. Allow it for this site and try again.'
		: name === 'NotFoundError'
			? 'No camera found.'
			: "Couldn't start the camera.";
}

/** Reads barcodes and QR codes from video frames: the browser's own
 * BarcodeDetector where there is one (Chrome on Android), else ZXing,
 * loaded only when the camera opens. */
export type FrameReader = (video: HTMLVideoElement) => Promise<string | null>;

const FORMATS = ['qr_code', 'ean_13', 'ean_8', 'upc_a', 'upc_e', 'code_128', 'code_39'];

interface Detector {
	detect(source: CanvasImageSource): Promise<{ rawValue: string }[]>;
}

export async function frameReader(): Promise<FrameReader> {
	const Native = (
		globalThis as {
			BarcodeDetector?: {
				new (o: { formats: string[] }): Detector;
				getSupportedFormats?: () => Promise<string[]>;
			};
		}
	).BarcodeDetector;
	if (Native) {
		try {
			const supported = (await Native.getSupportedFormats?.()) ?? FORMATS;
			const detector = new Native({ formats: FORMATS.filter((f) => supported.includes(f)) });
			return async (video) => {
				const found = await detector.detect(video);
				return found[0]?.rawValue ?? null;
			};
		} catch {
			// Fall through to ZXing.
		}
	}
	const z = await import('@zxing/library');
	const hints = new Map();
	hints.set(z.DecodeHintType.POSSIBLE_FORMATS, [
		z.BarcodeFormat.QR_CODE,
		z.BarcodeFormat.EAN_13,
		z.BarcodeFormat.EAN_8,
		z.BarcodeFormat.UPC_A,
		z.BarcodeFormat.UPC_E,
		z.BarcodeFormat.CODE_128,
		z.BarcodeFormat.CODE_39
	]);
	hints.set(z.DecodeHintType.TRY_HARDER, true);
	const reader = new z.MultiFormatReader();
	reader.setHints(hints);
	const canvas = document.createElement('canvas');
	const ctx = canvas.getContext('2d', { willReadFrequently: true });
	return async (video) => {
		const w = video.videoWidth;
		const h = video.videoHeight;
		if (!ctx || !w || !h) return null;
		// Smaller frames decode faster and still read a barcode filling the view.
		const scale = Math.min(1, 960 / Math.max(w, h));
		canvas.width = Math.round(w * scale);
		canvas.height = Math.round(h * scale);
		ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
		const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
		const lum = new Uint8ClampedArray(canvas.width * canvas.height);
		for (let i = 0, j = 0; j < lum.length; i += 4, j++) {
			lum[j] = (data[i] * 299 + data[i + 1] * 587 + data[i + 2] * 114) / 1000;
		}
		try {
			const source = new z.RGBLuminanceSource(lum, canvas.width, canvas.height);
			return reader.decode(new z.BinaryBitmap(new z.HybridBinarizer(source))).getText();
		} catch {
			return null;
		} finally {
			reader.reset();
		}
	};
}
