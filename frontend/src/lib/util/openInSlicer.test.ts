import { describe, expect, it } from 'vitest';
import { SLICERS, isMac, rememberSlicer, rememberedSlicer, slicerLink } from './openInSlicer.ts';

const URL_ = 'http://rc.lan/api/open/abc/Benchy.3mf';
const ENC = 'http%3A%2F%2Frc.lan%2Fapi%2Fopen%2Fabc%2FBenchy.3mf';

describe('opening a file in a slicer', () => {
	it('lists each slicer once, PrusaSlicer last as a download', () => {
		const ids = SLICERS.map((s) => s.id);
		expect(new Set(ids).size).toBe(ids.length);
		expect(ids).toEqual([
			'bambustudio',
			'orcaslicer',
			'cura',
			'elegooslicer',
			'snapmaker-orca',
			'crealityprint',
			'qidistudio',
			'prusaslicer'
		]);
		expect(SLICERS.at(-1)?.download).toBe(true);
	});

	it('makes the link each one opens', () => {
		expect(slicerLink('bambustudio', URL_, false)).toBe(`bambustudio://open?file=${ENC}`);
		expect(slicerLink('orcaslicer', URL_, false)).toBe(`orcaslicer://open?file=${ENC}`);
		expect(slicerLink('cura', URL_, false)).toBe(`cura://open?file=${ENC}`);
		expect(slicerLink('elegooslicer', URL_, false)).toBe(`elegooslicer://open?file=${ENC}`);
		expect(slicerLink('snapmaker-orca', URL_, false)).toBe(`snapmaker-orca://open?file=${ENC}`);
		expect(slicerLink('crealityprint', URL_, false)).toBe(`crealityprintlink://open?file=${ENC}`);
		expect(slicerLink('qidistudio', URL_, false)).toBe(`qidistudio://open?file=${ENC}`);
	});

	it('uses the macOS forms of Bambu Studio and QIDI Studio on a Mac', () => {
		expect(slicerLink('bambustudio', URL_, true)).toBe(`bambustudioopen://${ENC}`);
		expect(slicerLink('qidistudio', URL_, true)).toBe(`qidistudioopen://${ENC}`);
		expect(slicerLink('orcaslicer', URL_, true)).toBe(`orcaslicer://open?file=${ENC}`);
	});

	it('has no link for PrusaSlicer, or a slicer it does not know', () => {
		expect(slicerLink('prusaslicer', URL_, false)).toBeNull();
		expect(slicerLink('nope', URL_, false)).toBeNull();
	});

	it('tells a Mac from its user agent', () => {
		expect(isMac('Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit')).toBe(true);
		expect(isMac('Mozilla/5.0 (Windows NT 10.0; Win64; x64)')).toBe(false);
		expect(isMac('Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)')).toBe(false);
	});

	it('remembers the last slicer, Bambu Studio until one is picked', () => {
		const store = new Map<string, string>();
		const storage = {
			getItem: (k: string) => store.get(k) ?? null,
			setItem: (k: string, v: string) => void store.set(k, v)
		};
		expect(rememberedSlicer(storage).id).toBe('bambustudio');
		rememberSlicer('cura', storage);
		expect(rememberedSlicer(storage).id).toBe('cura');
		// A download isn't remembered: the button opens a slicer.
		rememberSlicer('prusaslicer', storage);
		expect(rememberedSlicer(storage).id).toBe('cura');
		store.set('rollcall-slicer', 'gone');
		expect(rememberedSlicer(storage).id).toBe('bambustudio');
		expect(rememberedSlicer(null).id).toBe('bambustudio');
	});
});
