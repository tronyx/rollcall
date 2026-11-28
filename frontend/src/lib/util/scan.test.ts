import { describe, expect, it } from 'vitest';
import {
	barcodeValue,
	bestCode,
	expandUpcE,
	stretchGray,
	validBarcode,
	validCode
} from './scan.ts';

describe('barcodes', () => {
	it('writes a UPC-E out as its UPC-A', () => {
		// One for each rule the sixth digit picks.
		expect(expandUpcE('01234505')).toBe('012000003455');
		expect(expandUpcE('04252614')).toBe('042100005264');
		expect(expandUpcE('01234531')).toBe('012300000451');
		expect(expandUpcE('01234542')).toBe('012340000052');
		expect(expandUpcE('01234567')).toBe('012345000067');
		expect(expandUpcE('21234567')).toBeNull();
		expect(expandUpcE('1234')).toBeNull();
	});

	it('keeps retail codes and drops others', () => {
		expect(barcodeValue({ rawValue: '0793897749366', format: 'ean_13' })).toBe('0793897749366');
		expect(barcodeValue({ rawValue: '793897749366', format: 'upc_a' })).toBe('793897749366');
		expect(barcodeValue({ rawValue: '01234505', format: 'upc_e' })).toBe('012000003455');
		expect(barcodeValue({ rawValue: '12345', format: 'ean_13' })).toBeNull();
	});

	it('checks the check digit', () => {
		expect(validBarcode('793897749366')).toBe(true);
		expect(validBarcode('0 793897 749366')).toBe(true);
		expect(validBarcode('5060665813013')).toBe(true);
		expect(validBarcode('96385074')).toBe(true);
		expect(validBarcode('793897749367')).toBe(false);
		expect(validBarcode('79389774936')).toBe(false);
		expect(validBarcode('abc')).toBe(false);
	});
});

describe('other codes', () => {
	it('keeps makers’ codes and prefers retail ones', () => {
		expect(barcodeValue({ rawValue: '03760505A', format: 'code_128' })).toBe('03760505A');
		expect(barcodeValue({ rawValue: 'http://x.example/a b', format: 'code_128' })).toBeNull();
		expect(
			bestCode([
				{ rawValue: '03760505A', format: 'code_128' },
				{ rawValue: '0793897749366', format: 'ean_13' }
			])
		).toBe('0793897749366');
		expect(validCode('A01-N0-1.75-1000-SPLFREE')).toBe(true);
		expect(validCode('6977252427531')).toBe(true);
		expect(validCode('793897749367')).toBe(false);
		expect(validCode('two words')).toBe(false);
	});

	it('stretches a dull photo to black and white', () => {
		// Four pixels between gray 100 and 150.
		const px = new Uint8ClampedArray([
			100, 100, 100, 255, 150, 150, 150, 255, 125, 125, 125, 255, 100, 100, 100, 255
		]);
		stretchGray(px);
		expect([px[0], px[4], px[8]]).toEqual([0, 255, 128]);
		expect(px[3]).toBe(255);
	});
});
