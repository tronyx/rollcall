// Photos of a filament's label, made small enough to send to the AI step.

import type { LabelPhoto } from '#lib/api/types.ts';

/** Photos in one go: the spool's label, the box, one more side. */
export const MAX_LABEL_PHOTOS = 3;

/**
 * The longest side sent. Claude scales larger pictures down to about this
 * anyway, and print on a label stays readable at it.
 */
export const LONG_EDGE = 1568;

/** The size to draw a `width` × `height` picture at, no side over `max`. */
export function fitWithin(
	width: number,
	height: number,
	max = LONG_EDGE
): { width: number; height: number } {
	const scale = Math.min(1, max / Math.max(width, height));
	return {
		width: Math.max(1, Math.round(width * scale)),
		height: Math.max(1, Math.round(height * scale))
	};
}

/** The base64 part of a `data:` URL. */
export function dataPart(dataUrl: string): string {
	const comma = dataUrl.indexOf(',');
	return comma < 0 ? '' : dataUrl.slice(comma + 1);
}

/**
 * A photo as a JPEG of at most LONG_EDGE pixels, turned the way the camera
 * held it. A phone's 12 MP photo of several MB becomes a few hundred KB.
 */
export async function shrinkPhoto(file: File): Promise<LabelPhoto> {
	let bitmap: ImageBitmap;
	try {
		bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
	} catch {
		throw new Error(`${file.name || 'That photo'} couldn't be opened. Use a JPEG or PNG photo`);
	}
	const size = fitWithin(bitmap.width, bitmap.height);
	const canvas = document.createElement('canvas');
	canvas.width = size.width;
	canvas.height = size.height;
	const ctx = canvas.getContext('2d');
	if (!ctx) throw new Error("This browser can't prepare the photo");
	ctx.drawImage(bitmap, 0, 0, size.width, size.height);
	bitmap.close();
	return { media_type: 'image/jpeg', data: dataPart(canvas.toDataURL('image/jpeg', 0.85)) };
}
