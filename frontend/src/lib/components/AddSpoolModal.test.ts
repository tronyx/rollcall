// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CatalogEntry, CatalogSize, ParseResult } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';
import AddSpoolModal from './AddSpoolModal.svelte';

// jsdom can't decode pictures; the shrinking itself is tested on its own.
vi.mock('#lib/util/labelPhoto.ts', async (original) => ({
	...(await original<typeof import('#lib/util/labelPhoto.ts')>()),
	shrinkPhoto: vi.fn(async (f: File) => ({ media_type: 'image/jpeg', data: btoa(f.name) }))
}));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const read: ParseResult = {
	url: '',
	final_url: null,
	fetched: false,
	blocked: false,
	complete: true,
	draft: {
		title: null,
		brand_name: 'eSUN',
		material_code: 'PLA',
		product_name: 'PLA+',
		color_name: 'Cold White',
		color_hex: '#F4F6F5',
		image_url: null,
		diameter_mm: 1.75,
		nominal_weight_g: 1000,
		price: null,
		currency: null,
		nozzle_temp_min_c: 205,
		nozzle_temp_max_c: 225,
		bed_temp_min_c: 60,
		bed_temp_max_c: 80,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: null,
		drying_time_min: null,
		finish: null,
		lot_number: 'B2405-17'
	},
	sources: { brand_name: 'llm', color_name: 'llm', lot_number: 'llm' },
	missing: [],
	warnings: []
};

function open(answer: (a: Asked) => unknown) {
	const asked = fakeServer(answer);
	render(AddSpoolModal, {
		open: true,
		materials: [],
		locations: [],
		onCreated: () => {},
		onMerged: () => {}
	});
	return asked;
}

const photo = (name: string) => new File(['x'], name, { type: 'image/jpeg' });

afterEach(() => vi.unstubAllGlobals());

describe('box barcodes', () => {
	const size = (barcodes: string[]): CatalogSize => ({
		weight_g: 1000,
		diameter_mm: 1.75,
		tare_g: 193,
		discontinued: false,
		from_id: null,
		barcodes
	});
	const galaxy = (barcodes: string[]): CatalogEntry => ({
		id: 'ofd-galaxy',
		source: 'ofd',
		brand_name: 'Prusament',
		material_code: 'PLA',
		product_name: 'PLA',
		color_name: 'Galaxy Black',
		color_hex: '#3D3E3D',
		color_hexes: [],
		finish: null,
		multi_color: null,
		td_value: null,
		density_g_cm3: null,
		nozzle_temp_min_c: 205,
		nozzle_temp_max_c: 225,
		bed_temp_min_c: null,
		bed_temp_max_c: null,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: null,
		drying_time_min: null,
		discontinued: false,
		sizes: [size(barcodes)]
	});

	function answer(results: CatalogEntry[] = []) {
		return (a: Asked) =>
			a.method === 'POST' && a.path === '/spools'
				? { status: 201, body: makeSpool({ id: 'new' }) }
				: a.path.startsWith('/catalog')
					? { enabled: true, results, sources: [{ source: 'ofd', count: results.length }] }
					: [];
	}
	const saved = (asked: Asked[]) =>
		asked.find((a) => a.method === 'POST' && a.path === '/spools')?.body as
			Record<string, unknown> | undefined;

	async function save(asked: Asked[]) {
		await fireEvent.click(await screen.findByRole('button', { name: 'Save spool' }));
		await waitFor(() => expect(saved(asked)).toBeTruthy());
		return saved(asked)!;
	}

	it('opens filled in from a scanned box', async () => {
		const asked = fakeServer(answer());
		const e = galaxy(['8594173675339', '0012345678905']);
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			barcode: '0012345678905',
			prefill: { entry: e, size: e.sizes[0] }
		});
		expect(((await screen.findByLabelText('Brand *')) as HTMLInputElement).value).toBe('Prusament');
		expect((screen.getByLabelText(/^Net weight/) as HTMLInputElement).value).toBe('1000');
		// The scanned code first, then the size's others, each once.
		expect((await save(asked)).barcodes).toEqual(['0012345678905', '8594173675339']);
	});

	it("a catalog pick sends its size's codes", async () => {
		const asked = fakeServer(answer([galaxy(['6938936716518'])]));
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {}
		});
		await fireEvent.input(await screen.findByRole('searchbox'), {
			target: { value: 'prusament galaxy' }
		});
		await fireEvent.click(
			await screen.findByRole('button', { name: /Galaxy Black/ }, { timeout: 2000 })
		);
		expect((await save(asked)).barcodes).toEqual(['6938936716518']);
	});

	it('goes back from a scanned box to the other ways to add one', async () => {
		fakeServer(answer());
		const e = galaxy([]);
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			prefill: { entry: e, size: e.sizes[0] }
		});
		await fireEvent.click(await screen.findByRole('button', { name: 'Back' }));
		expect(await screen.findByRole('button', { name: 'Fetch details' })).toBeTruthy();
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('button', { name: 'Save spool' })).toBeNull();
	});

	it("doesn't link a catalog size's codes to a filament changed after the pick", async () => {
		const asked = fakeServer(answer());
		const e = galaxy(['8594173675339']);
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			barcode: '0012345678905',
			prefill: { entry: e, size: e.sizes[0] }
		});
		await fireEvent.input(await screen.findByLabelText(/^Color name/), {
			target: { value: 'Galaxy Purple' }
		});
		// The box you scanned is still yours to say; the catalog's codes are Galaxy Black's.
		expect((await save(asked)).barcodes).toEqual(['0012345678905']);
	});

	it('sends no codes when there are none', async () => {
		const asked = fakeServer(answer());
		const e = galaxy([]);
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			prefill: { entry: e, size: e.sizes[0] }
		});
		expect('barcodes' in (await save(asked))).toBe(false);
	});
});

describe('a tag Rollcall did not write', () => {
	it('opens filled in from what the tag says', async () => {
		fakeServer(() => []);
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			draft: {
				...read.draft,
				brand_name: 'Overture',
				product_name: null,
				color_name: null,
				color_hex: '#FF0000',
				color_hexes: ['#FF0000'],
				multi_color: null,
				finish: 'silk',
				nozzle_temp_min_c: 200,
				nozzle_temp_max_c: 220,
				lot_number: null
			}
		});
		expect(((await screen.findByLabelText('Brand *')) as HTMLInputElement).value).toBe('Overture');
		expect((screen.getByLabelText('Nozzle temp minimum') as HTMLInputElement).value).toBe('200');
		expect((screen.getByLabelText('Bed temp maximum') as HTMLInputElement).value).toBe('80');
		expect((screen.getByLabelText(/^Color name/) as HTMLInputElement).value).toBe('');
	});
});

describe('reading a label', () => {
	it('fills the form from photos of the label, lot number included', async () => {
		const asked = open((a) =>
			a.path === '/ai'
				? { provider: 'claude', reads_labels: true }
				: a.path === '/filaments/read-label'
					? read
					: []
		);
		const input = (await screen.findByTestId('label-photos')) as HTMLInputElement;
		expect(screen.getByRole('button', { name: 'Read a label' })).toBeTruthy();
		// Four picked: the first three go.
		await fireEvent.change(input, {
			target: { files: [photo('a.jpg'), photo('b.jpg'), photo('c.jpg'), photo('d.jpg')] }
		});
		expect(((await screen.findByLabelText(/^Brand/)) as HTMLInputElement).value).toBe('eSUN');
		expect((screen.getByLabelText('Lot number') as HTMLInputElement).value).toBe('B2405-17');
		expect(screen.getByText(/Nothing in the catalog matches this label/)).toBeTruthy();
		const sent = asked.find((a) => a.path === '/filaments/read-label')!;
		expect(sent.method).toBe('POST');
		expect((sent.body as { photos: unknown[] }).photos).toHaveLength(3);
	});

	it('says why it could not read them, and stays put', async () => {
		open((a) =>
			a.path === '/ai'
				? { provider: 'local', reads_labels: true }
				: a.path === '/filaments/read-label'
					? refusal(503, 'unavailable', 'Claude couldn’t read the photos: it timed out')
					: []
		);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		expect(await screen.findByText('Claude couldn’t read the photos: it timed out.')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Read a label' })).toBeTruthy();
	});

	it('is offered without an AI step, the text on the label being read anyway', async () => {
		open((a) => (a.path === '/ai' ? { provider: 'none', reads_labels: true } : []));
		expect(await screen.findByRole('button', { name: 'Read a label' })).toBeTruthy();
		expect(screen.getByText(/If an AI step is set up/)).toBeTruthy();
	});

	it('is not offered when the server says it cannot read labels', async () => {
		open((a) => (a.path === '/ai' ? { provider: 'none', reads_labels: false } : []));
		expect(await screen.findByRole('button', { name: 'Fetch details' })).toBeTruthy();
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('button', { name: 'Read a label' })).toBeNull();
	});

	async function readAndSave(sources: ParseResult['sources']) {
		const asked = open((a) =>
			a.path === '/ai'
				? { provider: 'none', reads_labels: true }
				: a.path === '/filaments/read-label'
					? { ...read, sources }
					: a.method === 'POST' && a.path === '/spools'
						? { status: 201, body: makeSpool({ id: 'new' }) }
						: []
		);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		await screen.findByLabelText(/^Brand/);
		return asked;
	}

	async function savedSource(asked: Asked[]) {
		await fireEvent.click(await screen.findByRole('button', { name: 'Save spool' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/spools')).toBe(true)
		);
		const body = asked.find((a) => a.method === 'POST' && a.path === '/spools')!.body as {
			filament: { spec_source: string };
		};
		return body.filament.spec_source;
	}

	it('marks fields read off the label by OCR to check, and saves them as scraped', async () => {
		const asked = await readAndSave({ brand_name: 'ocr', color_name: 'ocr', lot_number: 'ocr' });
		// Brand and color; the lot number has no hint.
		expect(screen.getAllByText('check')).toHaveLength(2);
		expect(await savedSource(asked)).toBe('scraped');
	});

	it('saves a label with a field the AI filled in as llm', async () => {
		const asked = await readAndSave({ brand_name: 'ocr', color_name: 'llm', lot_number: 'ocr' });
		expect(await savedSource(asked)).toBe('llm');
	});

	const entry = (color: string, over: Partial<CatalogEntry> = {}): CatalogEntry => ({
		id: `esun-pla-${color}`,
		source: 'ofd',
		brand_name: 'eSUN',
		material_code: 'PLA',
		product_name: 'PLA+',
		color_name: color,
		color_hex: '#FFFFFF',
		color_hexes: [],
		finish: null,
		multi_color: null,
		td_value: null,
		density_g_cm3: 1.24,
		nozzle_temp_min_c: 210,
		nozzle_temp_max_c: 230,
		bed_temp_min_c: null,
		bed_temp_max_c: null,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: null,
		drying_time_min: null,
		discontinued: false,
		sizes: [
			{
				weight_g: 250,
				diameter_mm: 1.75,
				tare_g: null,
				discontinued: false,
				from_id: null,
				barcodes: []
			},
			{
				weight_g: 1000,
				diameter_mm: 1.75,
				tare_g: 220,
				discontinued: false,
				from_id: null,
				barcodes: []
			}
		],
		...over
	});

	function withCatalog(results: CatalogEntry[]) {
		return open((a) =>
			a.path === '/ai'
				? { provider: 'claude', reads_labels: true }
				: a.path === '/filaments/read-label'
					? read
					: a.path.startsWith('/catalog')
						? { enabled: true, results, sources: [{ source: 'ofd', count: results.length }] }
						: []
		);
	}

	it('offers the catalog records that are the label, and fills in the one picked', async () => {
		const asked = withCatalog([
			entry('Cold White'),
			entry('Black'),
			entry('White', { brand_name: 'Elegoo' })
		]);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		expect(await screen.findByText('Is it one of these?')).toBeTruthy();
		// Only the cold white eSUN: the black is another color, the other another brand.
		const picks = screen
			.getAllByRole('button')
			.filter((b) => b.closest('li'))
			.map((b) => b.textContent);
		expect(picks.some((t) => t?.includes('Cold White'))).toBe(true);
		expect(picks.some((t) => t?.includes('Black') || t?.includes('Elegoo'))).toBe(false);
		expect(asked.some((a) => a.path.startsWith('/catalog?q=esun+pla+cold+white'))).toBe(true);
		await fireEvent.click(screen.getByRole('button', { name: /Cold White/ }));
		expect(await screen.findByText(/with the lot number\s+from the label/)).toBeTruthy();
		expect((screen.getByLabelText('Lot number') as HTMLInputElement).value).toBe('B2405-17');
		// The catalog's temperatures; the bed's, which it leaves out, from the label.
		expect((screen.getByLabelText('Nozzle temp minimum') as HTMLInputElement).value).toBe('210');
		expect((screen.getByLabelText('Bed temp minimum') as HTMLInputElement).value).toBe('60');
		// The label's 1 kg size, with that spool's empty weight.
		expect((screen.getByLabelText(/^Net weight/) as HTMLInputElement).value).toBe('1000');
	});

	it('links the box barcodes of the catalog record the label is', async () => {
		const coded = entry('Cold White');
		coded.sizes[1] = { ...coded.sizes[1], barcodes: ['6938936716518'] };
		const asked = open((a) =>
			a.path === '/ai'
				? { provider: 'claude', reads_labels: true }
				: a.path === '/filaments/read-label'
					? read
					: a.path.startsWith('/catalog')
						? { enabled: true, results: [coded], sources: [{ source: 'ofd', count: 1 }] }
						: a.method === 'POST' && a.path === '/spools'
							? { status: 201, body: makeSpool({ id: 'new' }) }
							: []
		);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		await fireEvent.click(await screen.findByRole('button', { name: /Cold White/ }));
		await fireEvent.click(await screen.findByRole('button', { name: 'Save spool' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/spools')).toBe(true)
		);
		const body = asked.find((a) => a.method === 'POST' && a.path === '/spools')!.body as {
			barcodes?: string[];
		};
		// The label's 1 kg size: its code, so scanning the box later finds the filament.
		expect(body.barcodes).toEqual(['6938936716518']);
	});

	it('adds a new filament from the label when none of them is it', async () => {
		withCatalog([entry('Cold White')]);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		await fireEvent.click(
			await screen.findByRole('button', { name: /None of these: add a new filament/ })
		);
		expect(((await screen.findByLabelText(/^Brand/)) as HTMLInputElement).value).toBe('eSUN');
		expect((screen.getByLabelText('Nozzle temp minimum') as HTMLInputElement).value).toBe('205');
		expect(screen.queryByText(/Nothing in the catalog matches/)).toBeNull();
	});
});

describe('importing a file', () => {
	it('closes and opens the import when asked', async () => {
		fakeServer(() => []);
		const onImportFile = vi.fn();
		render(AddSpoolModal, {
			open: true,
			materials: [],
			locations: [],
			onCreated: () => {},
			onMerged: () => {},
			onImportFile
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Import a file' }));
		expect(onImportFile).toHaveBeenCalledOnce();
	});
});
