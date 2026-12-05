// A filament's finish and how it carries several colors: the lists the forms
// and filters offer, and the same guesses from names the server makes.

import type { Finish, MultiColor } from '#lib/api/types.ts';

/** Finishes in the order the pickers list them. */
export const FINISHES: { value: Finish; label: string }[] = [
	{ value: 'glossy', label: 'Glossy' },
	{ value: 'matte', label: 'Matte' },
	{ value: 'silk', label: 'Silk' },
	{ value: 'translucent', label: 'Translucent' },
	{ value: 'sparkle', label: 'Sparkle' },
	{ value: 'glow', label: 'Glow in the dark' },
	{ value: 'marble', label: 'Marble' },
	{ value: 'wood', label: 'Wood' },
	{ value: 'carbon', label: 'Carbon fiber' }
];

export const MULTI_COLORS: { value: MultiColor; label: string }[] = [
	{ value: 'coextruded', label: 'Side by side (dual or tri-color)' },
	{ value: 'gradient', label: 'Changing along the spool (rainbow)' }
];

/** The most colors one filament can list. The server refuses more. */
export const MAX_COLORS = 8;

export function finishLabel(finish: Finish | null | undefined): string {
	return FINISHES.find((f) => f.value === finish)?.label ?? '';
}

// The same lists, in the same order, as `backend/src/models/filament.rs`: a
// finish in the name beats the plainer ones after it.
const FINISH_WORDS: [Finish, RegExp][] = [
	['glow', /\bglow|\bluminous\b|phosphorescent/i],
	['sparkle', /\bgalaxy\b|sparkl|glitter|twinkl|stardust/i],
	['marble', /\bmarble|\bgranite\b/i],
	['wood', /\bwood|\bbamboo\b/i],
	['silk', /\bsilk/i],
	['matte', /\bmatte?\b/i],
	['translucent', /translucent|transparent|\bclear\b/i],
	['glossy', /\bgloss(?:y)?\b/i]
];
const CARBON_WORDS = /\bcarbon[\s-]*fib(?:er|re)\b/i;
const GRADIENT_WORDS = /rainbow|gradient|\bgradual|multi[\s-]?colou?r|colou?r[\s-]?chang/i;
const COEXTRUDED_WORDS =
	/\bdual\b|\btri\b|co-?extru|(?:\b(?:dual|duo|bi|tri|two|three)[\s-]?(?:colou?r|tone))/i;

function joined(names: (string | null | undefined)[]): string {
	return names.filter(Boolean).join(' ');
}

/**
 * A finish from what a filament is called: its product line and color
 * ("Silk Gold", "Galaxy Black") and its material code (PLA-SILK, PETG-CF).
 * Null when nothing says.
 */
export function guessFinish(
	materialCode: string | null | undefined,
	names: (string | null | undefined)[]
): Finish | null {
	const text = joined(names);
	const word = FINISH_WORDS.find(([, re]) => re.test(text));
	if (word) return word[0];
	const parts = (materialCode ?? '').toUpperCase().split('-').slice(1);
	if (parts.includes('SILK')) return 'silk';
	if (parts.includes('MATTE')) return 'matte';
	if (parts.includes('WOOD')) return 'wood';
	if (parts.some((p) => p.startsWith('CF')) || CARBON_WORDS.test(text)) return 'carbon';
	return null;
}

/** How a filament of several colors carries them, from what it is called. */
export function guessMultiColor(names: (string | null | undefined)[]): MultiColor | null {
	const text = joined(names);
	if (GRADIENT_WORDS.test(text)) return 'gradient';
	if (COEXTRUDED_WORDS.test(text)) return 'coextruded';
	return null;
}

/**
 * A material code as the server stores it: capitals, with spaces, underscores
 * and slashes as single dashes. Null when it could not be a code.
 */
export function materialCode(text: string): string | null {
	const code = text
		.trim()
		.toUpperCase()
		.replace(/[\s_/]+/g, '-')
		.replace(/-+/g, '-')
		.replace(/^-+|-+$/g, '');
	return /^[A-Z0-9][A-Z0-9+-]{0,23}$/.test(code) ? code : null;
}
