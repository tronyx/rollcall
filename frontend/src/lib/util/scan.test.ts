import { describe, expect, it } from 'vitest';
import { barcodeValue, expandUpcE, validBarcode } from './scan.ts';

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
