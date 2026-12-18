// The pictures of printers and dryers: our own line drawings of the common
// models, a few generic shapes for the rest, and the matching of a name someone
// typed to the right one. The drawings use only currentColor and the --pic-*
// variables in app.css, so they follow the theme.

export type Kind = 'printer' | 'dryer';

export interface Known {
	maker: string;
	model: string;
	/** Other names the model goes by, without the maker. */
	aliases: string[];
	/** The drawing's file name, without .svg, in printers/ or dryers/. */
	drawing: string;
	kind: Kind;
}

// Each drawing is its own small file, fetched the first time a page shows it,
// so the app doesn't load all of them up front.
const files = import.meta.glob('./{printers,dryers}/*.svg', {
	query: '?raw',
	import: 'default'
}) as Record<string, () => Promise<string>>;
const loaded = new Map<string, string>();

const path = (kind: Kind, stem: string) => `./${kind}s/${stem}.svg`;

/** A drawing's markup if it has been loaded already, so a page can show it at once. */
export function loadedDrawing(kind: Kind, stem: string): string | undefined {
	return loaded.get(path(kind, stem));
}

/** A drawing's markup, from its file name without .svg. Empty if there is no such drawing. */
export async function loadDrawing(kind: Kind, stem: string): Promise<string> {
	const key = path(kind, stem);
	const have = loaded.get(key);
	if (have !== undefined) return have;
	const markup = files[key] ? await files[key]() : '';
	loaded.set(key, markup);
	return markup;
}

const PRINTERS: Omit<Known, 'kind'>[] = [
	{ maker: 'Bambu Lab', model: 'P2S', aliases: [], drawing: 'bambu-lab-p2s' },
	{ maker: 'Bambu Lab', model: 'A1', aliases: [], drawing: 'bambu-lab-a1' },
	{ maker: 'Bambu Lab', model: 'P3C', aliases: ['P3C Combo'], drawing: 'bambu-lab-p3c' },
	{ maker: 'Bambu Lab', model: 'H3C', aliases: ['H3C Combo'], drawing: 'bambu-lab-h3c' },
	{ maker: 'Bambu Lab', model: 'X2D', aliases: ['X2D Combo'], drawing: 'bambu-lab-x2d' },
	{ maker: 'Bambu Lab', model: 'H2C', aliases: ['H2C Combo'], drawing: 'bambu-lab-h2c' },
	{
		maker: 'Bambu Lab',
		model: 'H2D',
		aliases: ['H2D Pro', 'H2D Combo', 'H2D Laser Edition'],
		drawing: 'bambu-lab-h2d'
	},
	{ maker: 'Bambu Lab', model: 'H2S', aliases: ['H2S Combo'], drawing: 'bambu-lab-h2s' },
	{ maker: 'Bambu Lab', model: 'P1S', aliases: ['P1S Combo'], drawing: 'bambu-lab-p1s' },
	{ maker: 'Bambu Lab', model: 'A2L', aliases: ['A2L Combo'], drawing: 'bambu-lab-a2l' },
	{
		maker: 'Bambu Lab',
		model: 'A1 mini',
		aliases: ['A1M', 'A1 mini Combo'],
		drawing: 'bambu-lab-a1-mini'
	},
	{
		maker: 'Bambu Lab',
		model: 'X1 Carbon',
		aliases: ['X1C', 'X1', 'X1E', 'X1 Carbon Combo'],
		drawing: 'bambu-lab-x1-carbon'
	},
	{ maker: 'Bambu Lab', model: 'P1P', aliases: [], drawing: 'bambu-lab-p1p' },
	{ maker: 'Snapmaker', model: 'U1', aliases: ['Snapmaker U1'], drawing: 'snapmaker-u1' },
	{
		maker: 'Snapmaker',
		model: 'Artisan',
		aliases: ['Artisan Premium', 'Snapmaker Artisan'],
		drawing: 'snapmaker-artisan'
	},
	{ maker: 'Creality', model: 'K3', aliases: ['K3 Multi-Material'], drawing: 'creality-k3' },
	{
		maker: 'Creality',
		model: 'K2 Plus',
		aliases: ['K2 Plus Combo', 'K2P'],
		drawing: 'creality-k2-plus'
	},
	{ maker: 'Creality', model: 'K2 Pro', aliases: ['K2 Pro Combo'], drawing: 'creality-k2-pro' },
	{ maker: 'Creality', model: 'K2', aliases: ['K2 Combo'], drawing: 'creality-k2' },
	{ maker: 'Creality', model: 'K2 SE', aliases: [], drawing: 'creality-k2-se' },
	{ maker: 'Creality', model: 'K1 Max', aliases: [], drawing: 'creality-k1-max' },
	{ maker: 'Creality', model: 'K1', aliases: ['K1C', 'K1C 2025'], drawing: 'creality-k1' },
	{ maker: 'Creality', model: 'SPARKX i8', aliases: [], drawing: 'creality-sparkx-i8' },
	{ maker: 'Creality', model: 'SPARKX i7', aliases: [], drawing: 'creality-sparkx-i7' },
	{ maker: 'Creality', model: 'Ender-3 V3 Mega', aliases: [], drawing: 'creality-ender-3-v3-mega' },
	{ maker: 'Creality', model: 'Ender-3 V3 Neo', aliases: [], drawing: 'creality-ender-3-v3-neo' },
	{
		maker: 'Creality',
		model: 'Ender-3 V3 SE',
		aliases: ['Ender-3 V3 KE'],
		drawing: 'creality-ender-3-v3-se'
	},
	{
		maker: 'Creality',
		model: 'Ender-3 V2',
		aliases: ['Ender-3', 'Ender-3 Pro', 'Ender-3 V2 Neo'],
		drawing: 'creality-ender-3-v2'
	},
	{ maker: 'Creality', model: 'Ender-5 Max', aliases: [], drawing: 'creality-ender-5-max' },
	{ maker: 'Creality', model: 'Creality Hi', aliases: ['Hi', 'Hi Combo'], drawing: 'creality-hi' },
	{ maker: 'Creality', model: 'mBox', aliases: [], drawing: 'creality-mbox' },
	{
		maker: 'Elegoo',
		model: 'Centauri Carbon 2',
		aliases: ['CC2', 'Centauri Carbon 2 Combo', 'Centauri 2', 'Centauri 2 Combo'],
		drawing: 'elegoo-centauri-carbon-2'
	},
	{
		maker: 'Elegoo',
		model: 'Centauri Carbon',
		aliases: ['CC', 'Elegoo CC'],
		drawing: 'elegoo-centauri-carbon'
	},
	{
		maker: 'Elegoo',
		model: 'OrangeStorm Giga',
		aliases: ['Giga', 'OrangeStorm'],
		drawing: 'elegoo-orangestorm-giga'
	},
	{ maker: 'Elegoo', model: 'Neptune 4 Max', aliases: ['N4 Max'], drawing: 'elegoo-neptune-4-max' },
	{
		maker: 'Elegoo',
		model: 'Neptune 4 Plus',
		aliases: ['N4 Plus'],
		drawing: 'elegoo-neptune-4-plus'
	},
	{
		maker: 'Elegoo',
		model: 'Neptune 4',
		aliases: ['Neptune 4 Pro', 'N4', 'N4 Pro'],
		drawing: 'elegoo-neptune-4'
	},
	{ maker: 'Anycubic', model: 'Kobra X', aliases: [], drawing: 'anycubic-kobra-x' },
	{ maker: 'Anycubic', model: 'Kobra 4', aliases: ['Kobra 4 Combo'], drawing: 'anycubic-kobra-4' },
	{
		maker: 'Anycubic',
		model: 'Kobra S1',
		aliases: ['S1', 'Kobra S1 Combo', 'Kobra S1 ACE 2 Pro Combo'],
		drawing: 'anycubic-kobra-s1'
	},
	{
		maker: 'Anycubic',
		model: 'Kobra S1 Max',
		aliases: ['S1 Max', 'Kobra S1 Max Combo'],
		drawing: 'anycubic-kobra-s1-max'
	},
	{
		maker: 'Anycubic',
		model: 'Kobra 3 Max V2',
		aliases: ['Kobra 3 Max', 'Kobra 3 Max V2 Combo'],
		drawing: 'anycubic-kobra-3-max-v2'
	},
	{
		maker: 'Anycubic',
		model: 'Kobra 3',
		aliases: ['Kobra 3 V2', 'Kobra 3 Combo', 'Kobra 3 V2 Combo'],
		drawing: 'anycubic-kobra-3'
	},
	{ maker: 'Flashforge', model: 'Creator 5 Pro', aliases: [], drawing: 'flashforge-creator-5-pro' },
	{ maker: 'Flashforge', model: 'Creator 5', aliases: [], drawing: 'flashforge-creator-5' },
	{ maker: 'Flashforge', model: 'AD5X', aliases: ['Adventurer 5X'], drawing: 'flashforge-ad5x' },
	{
		maker: 'Flashforge',
		model: 'Adventurer 5M Pro',
		aliases: ['AD5M Pro'],
		drawing: 'flashforge-adventurer-5m-pro'
	},
	{
		maker: 'Flashforge',
		model: 'Adventurer 5M',
		aliases: ['AD5M'],
		drawing: 'flashforge-adventurer-5m'
	},
	{ maker: 'Sovol', model: 'SV08 Max', aliases: [], drawing: 'sovol-sv08-max' },
	{ maker: 'Sovol', model: 'SV08', aliases: [], drawing: 'sovol-sv08' },
	{ maker: 'Sovol', model: 'M1D', aliases: ['DualX'], drawing: 'sovol-m1d' },
	{ maker: 'Sovol', model: 'SV06', aliases: ['SV06 Plus'], drawing: 'sovol-sv06' },
	{ maker: 'QIDI Tech', model: 'Q2', aliases: [], drawing: 'qidi-q2' },
	{ maker: 'QIDI Tech', model: 'Q2C', aliases: [], drawing: 'qidi-q2c' },
	{ maker: 'QIDI Tech', model: 'Plus4', aliases: [], drawing: 'qidi-plus4' },
	{ maker: 'QIDI Tech', model: 'Q1 Pro', aliases: [], drawing: 'qidi-q1-pro' },
	{ maker: 'QIDI Tech', model: 'X-Max 3', aliases: [], drawing: 'qidi-x-max-3' },
	{ maker: 'QIDI Tech', model: 'Max4', aliases: [], drawing: 'qidi-max4' },
	{ maker: 'QIDI Tech', model: 'Plus5', aliases: [], drawing: 'qidi-plus5' },
	{
		maker: 'Prusa Research',
		model: 'Prusa CORE One+',
		aliases: [
			'CORE One',
			'C1',
			'CORE One+ HighTemp',
			'CORE One+ Critical Infrastructure',
			'CORE One+ Kit'
		],
		drawing: 'prusa-core-one-plus'
	},
	{
		maker: 'Prusa Research',
		model: 'Prusa CORE One+ INDX 8-Tool',
		aliases: ['CORE One INDX', 'CORE One+ INDX'],
		drawing: 'prusa-core-one-plus-indx-8-tool'
	},
	{
		maker: 'Prusa Research',
		model: 'Prusa CORE One L+',
		aliases: ['CORE One L', 'CORE One L+ HighTemp', 'CORE One L+ Critical Infrastructure'],
		drawing: 'prusa-core-one-l-plus'
	},
	{
		maker: 'Prusa Research',
		model: 'Prusa CORE One L+ INDX 8-Tool',
		aliases: ['CORE One L INDX'],
		drawing: 'prusa-core-one-l-plus-indx-8-tool'
	},
	{
		maker: 'Prusa Research',
		model: 'Prusa XL+',
		aliases: ['XL', 'Original Prusa XL', 'XL+ Active Heater', 'XL+ Critical Infrastructure'],
		drawing: 'prusa-xl-plus'
	},
	{
		maker: 'Prusa Research',
		model: 'Original Prusa MK4S',
		aliases: ['MK4S', 'MK4', 'Signature Oak', 'MK4S Kit'],
		drawing: 'prusa-mk4s'
	},
	{
		maker: 'Prusa Research',
		model: 'Original Prusa MK3S+',
		aliases: ['MK3S+', 'MK3S', 'MK3'],
		drawing: 'prusa-mk3s-plus'
	},
	{
		maker: 'Prusa Research',
		model: 'Original Prusa MINI+',
		aliases: ['MINI', 'MINI+'],
		drawing: 'prusa-mini-plus'
	},
	{ maker: 'Prusa Research', model: 'Prusa Pro HT90', aliases: ['HT90'], drawing: 'prusa-pro-ht90' }
];

const DRYERS: Omit<Known, 'kind'>[] = [
	{
		maker: 'Sunlu',
		model: 'S1 Plus',
		aliases: ['S1', 'FilaDryer S1 Plus'],
		drawing: 'sunlu-s1-plus'
	},
	{
		maker: 'Sunlu',
		model: 'S2 Filament Dryer',
		aliases: ['S2', 'FilaDryer S2'],
		drawing: 'sunlu-s2'
	},
	{ maker: 'Sunlu', model: 'FilaDryer E2', aliases: ['E2'], drawing: 'sunlu-e2' },
	{ maker: 'Sunlu', model: 'FilaDryer SP2', aliases: ['SP2'], drawing: 'sunlu-sp2' },
	{ maker: 'Sunlu', model: 'FilaDryer S4', aliases: ['S4'], drawing: 'sunlu-s4' },
	{ maker: 'Sunlu', model: 'FilaDryer S4 Pro', aliases: ['S4 Pro'], drawing: 'sunlu-s4-pro' },
	{ maker: 'Sovol', model: 'SH01', aliases: [], drawing: 'sovol-sh01' },
	{ maker: 'Sovol', model: 'SH02', aliases: [], drawing: 'sovol-sh02' },
	{ maker: 'Sovol', model: 'SH03', aliases: ['SH04'], drawing: 'sovol-sh03' },
	{
		maker: 'Comgrow',
		model: 'Filament Dryer Box SH02',
		aliases: ['SH02'],
		drawing: 'comgrow-sh02'
	},
	{ maker: 'Comgrow', model: 'SH03 4-Spool Dual Zone', aliases: ['SH03'], drawing: 'comgrow-sh03' },
	{ maker: 'Elegoo', model: 'H1 HT', aliases: ['H1 HT x 2'], drawing: 'elegoo-h1-ht' },
	{
		maker: 'Creality',
		model: 'SpacePi X4',
		aliases: ['SpacePi X4L', 'X4L', 'X4 Lite', 'X4'],
		drawing: 'creality-spacepi-x4'
	},
	{
		maker: 'Creality',
		model: 'Space Pi Filament Dryer Plus',
		aliases: [
			'Space Pi Plus',
			'Space Pi',
			'Space Pi Filament Dryer V2 Plus',
			'Space Pi Filament Dryer'
		],
		drawing: 'creality-space-pi-plus'
	},
	{
		maker: 'Creality',
		model: 'Multi-kilo Filament Dryer',
		aliases: ['Multi kilo dryer', 'Multi-kilo'],
		drawing: 'creality-multi-kilo-dryer'
	},
	{
		maker: 'Creality',
		model: 'Filament Dry Box 2.0',
		aliases: ['Dry Box 2.0', 'Filament Dry Box'],
		drawing: 'creality-filament-dry-box-2'
	},
	{
		maker: 'Flashforge',
		model: 'VDS Filament Dry Box',
		aliases: ['VDS'],
		drawing: 'flashforge-vds'
	},
	{
		maker: 'Polymaker',
		model: 'PolyDryer',
		aliases: ['PolyDryer Box', 'PolyDryer dock'],
		drawing: 'polymaker-polydryer'
	},
	{
		maker: 'Polymaker',
		model: 'PolyDryer Box XL',
		aliases: ['PolyDryer XL'],
		drawing: 'polymaker-polydryer-box-xl'
	},
	{ maker: 'eSUN', model: 'eBOX Plus', aliases: [], drawing: 'esun-ebox-plus' },
	{ maker: 'eSUN', model: 'eBOX Pro', aliases: [], drawing: 'esun-ebox-pro' },
	{ maker: 'eSUN', model: 'eBOX Lite', aliases: [], drawing: 'esun-ebox-lite' }
];

const LISTS: Record<Kind, Known[]> = {
	printer: PRINTERS.map((k) => ({ ...k, kind: 'printer' as const })),
	dryer: DRYERS.map((k) => ({ ...k, kind: 'dryer' as const }))
};

/** The models we have a drawing for. */
export function known(kind: Kind): Known[] {
	return LISTS[kind];
}

/** "Maker Model" for each known model, sorted, for a list of suggestions. A
 * model whose name already says its maker ("Prusa CORE One+") stands alone. */
export function suggestions(kind: Kind): string[] {
	return LISTS[kind]
		.map((k) => {
			const first = k.maker.split(/\s+/)[0].toLowerCase();
			return k.model.toLowerCase().split(/\s+/).includes(first) ? k.model : `${k.maker} ${k.model}`;
		})
		.sort((a, b) => a.localeCompare(b));
}

/** Lowercase, letters and digits only, with + read as "plus". */
function norm(s: string): string {
	return s
		.toLowerCase()
		.replace(/\+/g, 'plus')
		.replace(/[^a-z0-9]/g, '');
}

/** The forms a maker is written in: its full name and its first word. */
function makerForms(maker: string): string[] {
	const first = norm(maker.split(/\s+/)[0]);
	return [...new Set([norm(maker), first])];
}

/** The names a model answers to without its maker: as written, and without a
 * leading "Original" or the maker's first word ("Prusa CORE One+" is also
 * "CORE One+"). */
function bareForms(k: Known): string[] {
	const first = makerForms(k.maker)[1];
	const out = new Set<string>();
	for (const name of [k.model, ...k.aliases]) {
		const base = norm(name);
		const noOriginal = base.replace(/^original/, '');
		for (const form of [base, noOriginal, noOriginal.replace(new RegExp(`^${first}`), '')]) {
			if (form.length >= 2) out.add(form);
		}
	}
	return [...out];
}

interface Index {
	/** "maker" + name: the maker's full name or first word, then a model or alias. */
	qualified: Map<string, Known>;
	/** A model or alias on its own. The first entry to claim a name keeps it. */
	bare: Map<string, Known>;
}

const INDEX = {} as Record<Kind, Index>;
for (const kind of ['printer', 'dryer'] as const) {
	const qualified = new Map<string, Known>();
	const bare = new Map<string, Known>();
	for (const k of LISTS[kind]) {
		for (const form of bareForms(k)) {
			if (!bare.has(form)) bare.set(form, k);
			for (const maker of makerForms(k.maker)) {
				if (!qualified.has(maker + form)) qualified.set(maker + form, k);
			}
		}
	}
	INDEX[kind] = { qualified, bare };
}

// What to draw for a model we don't know, from words in its name. The first
// shape whose words appear wins; the last resort is the generic drawing.
const SHAPES: Record<Kind, [stem: string, words: RegExp][]> = {
	printer: [
		['shape-multi-head', /\b(idex|indx|tool ?changers?|multi ?(head|tool)|dual ?x|toolhead)/],
		['shape-large-format', /\b(giga|large format|xxl|gigantic)/],
		[
			'shape-open-corexy',
			/\b(voron|rat ?rig|trident|switchwire|v ?core|hevort|sv0?8|core ?xy|vzbot|annex)/
		],
		[
			'shape-open-bedslinger',
			/\b(ender|neptune|kobra|mk ?[2-4]|i3|cr ?-?10|bed ?slinger|sidewinder|genius|artillery|mini|a1)/
		],
		[
			'shape-enclosed-box',
			/\b(enclosed|enclosure|x1|x2|k1|k2|p1|p2|h2|q1|q2|carbon|centauri|creator|core ?one|adventurer|plus ?4|max ?[34])/
		]
	],
	dryer: [
		['shape-dryer-oven', /\b(oven)/],
		['shape-dryer-storage-box', /\b(dry ?box|storage|dehumidif|desiccant|container|cabinet)/],
		[
			'shape-dryer-multi-box',
			/\b(multi|dual|2 ?spool|two ?spool|3 ?spool|4 ?spool|four ?spool|2x|4x)/
		],
		['shape-dryer-single-box', /\b(single|1 ?spool|one ?spool)/]
	]
};
const GENERIC: Record<Kind, string> = { printer: 'shape-printer', dryer: 'shape-dryer' };

/**
 * The drawing for a printer or dryer model, as its file name without .svg.
 * Tries, in order: the maker and model together, the model or an alias alone, a
 * shape picked from words in the name, and last the generic drawing. It never
 * gives nothing.
 */
export function drawingStem(kind: Kind, model: string | null): string {
	const name = (model ?? '').trim();
	const key = norm(name);
	if (key) {
		const { qualified, bare } = INDEX[kind];
		// Prusa's own names start with "Original", which the index drops.
		const short = key.replace(/^original/, '');
		const hit = qualified.get(key) ?? bare.get(key) ?? qualified.get(short) ?? bare.get(short);
		if (hit) return hit.drawing;
		const words = name.toLowerCase().replace(/[^a-z0-9]+/g, ' ');
		for (const [stem, re] of SHAPES[kind]) {
			if (re.test(words)) return stem;
		}
	}
	return GENERIC[kind];
}
