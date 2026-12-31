// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { done, fakeServer, refusal } from '../testing/server.ts';
import Pair from './Pair.svelte';

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

async function fill(pem = '') {
	await fireEvent.input(screen.getByLabelText("Rollcall's address"), {
		target: { value: 'https://rollcall.example.com' }
	});
	await fireEvent.input(screen.getByLabelText('Pairing code'), {
		target: { value: 'ABCD-EFGH-JKLM' }
	});
	if (pem)
		await fireEvent.input(screen.getByLabelText("Rollcall's certificate"), {
			target: { value: pem }
		});
	await fireEvent.click(screen.getByRole('button', { name: 'Pair' }));
}

describe('Pair', () => {
	it('says plain HTTP is not supported', () => {
		render(Pair, { trust: false, onpaired: vi.fn() });
		expect(screen.getByText(/Plain HTTP isn't supported\./)).toBeTruthy();
	});

	it('sends the address, the code and the certificate', async () => {
		const asked = fakeServer(() => done);
		const onpaired = vi.fn();
		render(Pair, { trust: false, onpaired });
		await fill('-----BEGIN CERTIFICATE-----');
		await waitFor(() => expect(onpaired).toHaveBeenCalled());
		expect(asked[0].path).toBe('/api/pair');
		expect(asked[0].body).toEqual({
			address: 'https://rollcall.example.com',
			code: 'ABCD-EFGH-JKLM',
			trust_pem: '-----BEGIN CERTIFICATE-----'
		});
	});

	it('leaves the certificate out when none is pasted, and says a saved one goes', async () => {
		const asked = fakeServer(() => done);
		const onpaired = vi.fn();
		render(Pair, { trust: true, onpaired });
		expect(
			screen.getByText(
				/A certificate from the last pairing is saved\. Leave this empty to remove it\./
			)
		).toBeTruthy();
		await fill();
		await waitFor(() => expect(onpaired).toHaveBeenCalled());
		expect(asked[0].body).toEqual({
			address: 'https://rollcall.example.com',
			code: 'ABCD-EFGH-JKLM'
		});
	});

	it("shows the Rollcall Connector's text when it is already paired", async () => {
		fakeServer(() =>
			refusal(409, 'already_paired', 'This Rollcall Connector is already paired. Unpair it first.')
		);
		render(Pair, { trust: false, onpaired: vi.fn() });
		await fill();
		expect(
			await screen.findByText('This Rollcall Connector is already paired. Unpair it first.')
		).toBeTruthy();
	});

	it("shows the Rollcall Connector's refusal", async () => {
		fakeServer(() =>
			refusal(
				400,
				'wrong_code',
				"That pairing code isn't right, or it has run out. Make a new one in Rollcall."
			)
		);
		const onpaired = vi.fn();
		render(Pair, { trust: false, onpaired });
		await fill();
		expect(
			await screen.findByText(
				"That pairing code isn't right, or it has run out. Make a new one in Rollcall."
			)
		).toBeTruthy();
		expect(onpaired).not.toHaveBeenCalled();
	});
});
