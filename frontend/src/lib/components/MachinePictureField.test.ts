// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import MachinePictureField from './MachinePictureField.svelte';

afterEach(() => vi.unstubAllGlobals());

const photo = (id: string) => ({ id, url: `/api/photos/${id}/file` });

describe('MachinePictureField', () => {
	it('uploads a picture for the printer', async () => {
		const asked = fakeServer(() => photo('new'));
		const onchange = vi.fn();
		render(MachinePictureField, {
			kind: 'printer',
			id: 'p1',
			model: 'Bambu Lab P2S',
			name: 'X1C',
			onchange
		});
		const input = screen.getByLabelText('Upload') as HTMLInputElement;
		const file = new File(['x'], 'p.png', { type: 'image/png' });
		await fireEvent.change(input, { target: { files: [file] } });
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		const post = asked.find((a) => a.method === 'POST' && a.path === '/photos');
		expect(post).toBeTruthy();
		expect((post!.body as FormData).get('printer_id')).toBe('p1');
		expect((post!.body as FormData).get('file')).toBeInstanceOf(File);
		expect(screen.getByRole('img', { name: 'Picture of X1C' }).getAttribute('src')).toBe(
			'/api/photos/new/file'
		);
	});

	it('takes a picture from a link for a dryer', async () => {
		const asked = fakeServer(() => ({ status: 201, body: photo('linked') }));
		const onchange = vi.fn();
		render(MachinePictureField, { kind: 'dryer', id: 'd1', model: null, name: 'Dry', onchange });
		await fireEvent.input(screen.getByLabelText('Link to a picture or product page'), {
			target: { value: 'https://example.com/dryer' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'From a link' }));
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(asked).toContainEqual({
			method: 'POST',
			path: '/photos/from-url',
			body: { url: 'https://example.com/dryer', dryer_id: 'd1' }
		});
		expect(screen.getByRole('img', { name: 'Picture of Dry' })).toBeTruthy();
	});

	it("shows the server's error for a bad link and keeps the picture", async () => {
		fakeServer(() => refusal(400, 'bad_request', 'That page has no picture.'));
		const onchange = vi.fn();
		render(MachinePictureField, {
			kind: 'printer',
			id: 'p1',
			model: 'Bambu Lab P2S',
			name: 'X1C',
			photoUrl: '/api/photos/old/file',
			onchange
		});
		await fireEvent.input(screen.getByLabelText('Link to a picture or product page'), {
			target: { value: 'https://example.com/nothing' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'From a link' }));
		expect(await screen.findByText('That page has no picture.')).toBeTruthy();
		expect(screen.getByRole('img', { name: 'Picture of X1C' }).getAttribute('src')).toBe(
			'/api/photos/old/file'
		);
		expect(onchange).not.toHaveBeenCalled();
	});

	it('removes the picture and shows the drawing again', async () => {
		const asked = fakeServer(() => ({ status: 204 }));
		const onchange = vi.fn();
		render(MachinePictureField, {
			kind: 'printer',
			id: 'p1',
			model: 'Bambu Lab P2S',
			name: 'X1C',
			photoUrl: '/api/photos/old/file',
			onchange
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
		await waitFor(() => expect(onchange).toHaveBeenCalled());
		expect(asked).toContainEqual({ method: 'DELETE', path: '/photos/old', body: null });
		expect(screen.getByRole('img', { name: 'Drawing of Bambu Lab P2S' })).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull();
	});

	it('has no Remove without a picture of your own', () => {
		render(MachinePictureField, { kind: 'printer', id: 'p1', model: 'Bambu Lab P2S' });
		expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull();
	});

	it('says a new printer gets its picture after saving', () => {
		render(MachinePictureField, { kind: 'printer', id: null, model: 'Bambu Lab P2S' });
		expect(screen.getByRole('img', { name: 'Drawing of Bambu Lab P2S' })).toBeTruthy();
		expect(screen.getByText(/add your own picture after you save/i)).toBeTruthy();
		expect(screen.queryByLabelText('Upload')).toBeNull();
	});
});
