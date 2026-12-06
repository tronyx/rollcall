// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ParseResult } from '#lib/api/types.ts';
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
		const sent = asked.find((a) => a.path === '/filaments/read-label')!;
		expect(sent.method).toBe('POST');
		expect((sent.body as { photos: unknown[] }).photos).toHaveLength(3);
	});

	it('says why it could not read them, and stays put', async () => {
		open((a) =>
			a.path === '/ai'
				? { provider: 'local', reads_labels: true }
				: a.path === '/filaments/read-label'
					? refusal(503, 'unavailable', 'The AI model couldn’t read the photos')
					: []
		);
		const input = await screen.findByTestId('label-photos');
		await fireEvent.change(input, { target: { files: [photo('a.jpg')] } });
		expect(await screen.findByText('The AI model couldn’t read the photos.')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Read a label' })).toBeTruthy();
	});

	it('is not offered without an AI step', async () => {
		open((a) => (a.path === '/ai' ? { provider: 'none', reads_labels: false } : []));
		expect(await screen.findByRole('button', { name: 'Fetch details' })).toBeTruthy();
		await new Promise((r) => setTimeout(r, 20));
		expect(screen.queryByRole('button', { name: 'Read a label' })).toBeNull();
	});
});
