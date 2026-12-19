import { describe, expect, it } from 'vitest';
import { drawingStem, known, loadDrawing, suggestions } from './catalog';

const raw = import.meta.glob('./{printers,dryers}/*.svg', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;
const file = (kind: string, stem: string) => raw[`./${kind}/${stem}.svg`];
const norm = (s: string) =>
	s
		.toLowerCase()
		.replace(/\+/g, 'plus')
		.replace(/[^a-z0-9]/g, '');

describe('printer drawings', () => {
	const x1 = 'bambu-lab-x1-carbon';
	const core = 'prusa-core-one-plus';

	it('finds a model however it is typed', () => {
		for (const name of ['Bambu Lab X1 Carbon', 'bambu x1c', 'X1-Carbon', '  x1  carbon ']) {
			expect(drawingStem('printer', name)).toBe(x1);
		}
	});

	it('reads + as plus', () => {
		for (const name of ['Prusa CORE One+', 'core one plus', 'Prusa Core One Plus']) {
			expect(drawingStem('printer', name)).toBe(core);
		}
	});

	it('finds Prusa models by their "Original Prusa" names', () => {
		const mk4s = 'prusa-mk4s';
		expect(mk4s).toBeTruthy();
		for (const name of ['Original Prusa MK4', 'Original Prusa MK4S', 'original prusa mk4']) {
			expect(drawingStem('printer', name)).toBe(mk4s);
		}
		expect(drawingStem('printer', 'Original Prusa MK3S')).toBe('prusa-mk3s-plus');
		expect(drawingStem('printer', 'Original Prusa MINI')).toBe('prusa-mini-plus');
	});

	it('draws an unknown MK4 variant as a bed slinger', () => {
		expect(drawingStem('printer', 'Prusa MK4 clone')).toBe('shape-open-bedslinger');
	});

	it('falls back to a shape for models it does not know', () => {
		expect(drawingStem('printer', 'Voron 2.4')).toBe('shape-open-corexy');
		expect(drawingStem('printer', 'Ender 3 S1')).toBe('shape-open-bedslinger');
		expect(drawingStem('printer', 'Some IDEX thing')).toBe('shape-multi-head');
		expect(drawingStem('printer', 'Bambu Lab X1E Pro 2')).toBe('shape-enclosed-box');
	});

	it('gives the generic printer for an unknown name or none', () => {
		const generic = 'shape-printer';
		expect(drawingStem('printer', 'Totally Unknown 9000')).toBe(generic);
		expect(drawingStem('printer', null)).toBe(generic);
		expect(drawingStem('printer', '   ')).toBe(generic);
	});
});

describe('dryer drawings', () => {
	it('finds a model however it is typed', () => {
		const s1 = drawingStem('dryer', 'Sunlu S1 Plus');
		expect(s1).toBe('sunlu-s1-plus');
		expect(drawingStem('dryer', 'sunlu s1+')).toBe(s1);
		expect(drawingStem('dryer', 'Comgrow SH02')).toBe('comgrow-sh02');
		expect(drawingStem('dryer', 'Sovol SH02')).toBe('sovol-sh02');
		expect(drawingStem('dryer', 'SH02')).toBe('sovol-sh02');
	});

	it('falls back to a shape, then the generic dryer', () => {
		expect(drawingStem('dryer', 'Acme Dry Box 5')).toBe('shape-dryer-storage-box');
		expect(drawingStem('dryer', 'Kitchen oven')).toBe('shape-dryer-oven');
		const generic = 'shape-dryer';
		expect(drawingStem('dryer', 'Totally Unknown 9000')).toBe(generic);
		expect(drawingStem('dryer', null)).toBe(generic);
	});
});

describe('catalog data', () => {
	it('has a drawing file for every entry', () => {
		for (const kind of ['printer', 'dryer'] as const) {
			const list = known(kind);
			expect(list.length).toBeGreaterThan(10);
			for (const k of list) {
				expect(k.kind).toBe(kind);
				expect(file(`${kind}s`, k.drawing), `${k.maker} ${k.model}`).toBeTruthy();
			}
		}
	});

	it('has no two entries claiming the same maker and alias', () => {
		for (const kind of ['printer', 'dryer'] as const) {
			const claimed = new Map<string, string>();
			for (const k of known(kind)) {
				for (const name of [k.model, ...k.aliases]) {
					const key = norm(k.maker) + '/' + norm(name);
					expect(claimed.get(key), `${k.maker} ${name}`).toBeUndefined();
					claimed.set(key, k.drawing);
				}
			}
		}
	});

	it("loads a drawing's markup when asked, and keeps it", async () => {
		const markup = await loadDrawing('printer', 'bambu-lab-x1-carbon');
		expect(markup).toBe(file('printers', 'bambu-lab-x1-carbon'));
		expect(await loadDrawing('printer', 'bambu-lab-x1-carbon')).toBe(markup);
		expect(await loadDrawing('dryer', 'no-such-drawing')).toBe('');
	});

	it('lists "Maker Model" suggestions, sorted, without saying the maker twice', () => {
		const list = suggestions('printer');
		expect(list).toContain('Bambu Lab X1 Carbon');
		expect(list).toContain('Prusa CORE One+');
		expect(list).toContain('Original Prusa MK4S');
		expect(list).toContain('Creality Hi');
		expect(list.filter((s) => /Prusa Research Prusa|Creality Creality/.test(s))).toEqual([]);
		expect(list).toEqual([...list].sort((a, b) => a.localeCompare(b)));
		expect(suggestions('dryer')).toContain('Sunlu S1 Plus');
	});

	it('uses only currentColor and the --pic-* variables for color', () => {
		const vars = ['body', 'dark', 'glass', 'accent', 'screen'].map((v) => `--pic-${v}`);
		for (const [path, svg] of Object.entries(raw)) {
			// A variable may carry a fallback hex; nothing else may be a hex color.
			expect(svg.replace(/var\((--[a-z-]+), #[0-9a-fA-F]{3,8}\)/g, 'var($1)'), path).not.toMatch(
				/#[0-9a-fA-F]{3,8}\b/
			);
			for (const [, name] of svg.matchAll(/var\((--[a-z-]+)/g)) expect(vars, path).toContain(name);
		}
	});
});
