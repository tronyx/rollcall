// Why a print failed: the reasons you can pick, and how they read.

import type { PrintFailureReason } from '#lib/api/types.ts';

/** Every reason, in the order the menu lists them. */
export const FAILURE_REASONS: { id: PrintFailureReason; label: string }[] = [
	{ id: 'adhesion', label: 'Came off the bed' },
	{ id: 'spaghetti', label: 'Spaghetti' },
	{ id: 'clog', label: 'Clog or under-extrusion' },
	{ id: 'layer_shift', label: 'Layer shift' },
	{ id: 'warping', label: 'Warping or cracking' },
	{ id: 'filament', label: 'Filament ran out, snapped or tangled' },
	{ id: 'power', label: 'Power or connection lost' },
	{ id: 'other', label: 'Something else' }
];

/** How a reason reads, or that none was given. */
export function failureLabel(reason: PrintFailureReason | null | undefined): string {
	return FAILURE_REASONS.find((r) => r.id === reason)?.label ?? 'No reason given';
}

/** The share of `prints` that didn't fail, in whole percent; null without prints. */
export function successRate(prints: number, failed: number): number | null {
	if (prints <= 0) return null;
	return Math.round(((prints - failed) / prints) * 100);
}
