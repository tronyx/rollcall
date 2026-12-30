import { describe, expect, it } from 'vitest';
import { convert, detect, guessMapping, toCsv } from './spoolImport.ts';
import { parseCsv, readFile } from './tableFile.ts';

const SPOOLMAN_CSV = [
	'archived,comment,filament.color_hex,filament.diameter,filament.material,filament.multi_color_hexes,filament.name,filament.price,filament.spool_weight,filament.vendor.empty_spool_weight,filament.vendor.name,filament.weight,id,initial_weight,location,lot_nr,price,spool_weight,used_weight',
	'False,Half used,1E1E1E,1.75,PLA,,Matte Black,19.99,,180,Elegoo,1000,1,1000.0,Shelf A,L123,,,400.5',
	'True,\'=SUM(1),FF0000,1.75,PETG,"FF0000,0000FF",Dual,25,170,,Sunlu,1000,2,,,,22.5,,1000',
	',,,1.75,ASA,,Plain,,,,,750,3,,,,,,0'
].join('\n');

describe('reading files', () => {
	it('reads CSV with quotes, commas and line breaks in cells', () => {
		expect(parseCsv('a,b\n"x, y","say ""hi""\nthere"\r\n1,2\n')).toEqual([
			['a', 'b'],
			['x, y', 'say "hi"\nthere'],
			['1', '2']
		]);
	});

	it('reads JSON, flattening nested objects with dots', () => {
		const f = readFile(
			'spools.json',
			JSON.stringify([
				{ id: 1, filament: { material: 'PLA', vendor: { name: 'Elegoo' } }, archived: false }
			])
		);
		expect(f.headers).toEqual(['id', 'filament.material', 'filament.vendor.name', 'archived']);
		expect(f.rows[0]['filament.vendor.name']).toBe('Elegoo');
		expect(f.rows[0].archived).toBe('false');
	});

	it('tells the apps apart by their columns', () => {
		expect(detect(readFile('x.csv', SPOOLMAN_CSV).headers)).toBe('spoolman');
		expect(detect(['Spool Name', 'Vendor', 'Material', 'Total weight [g]'])).toBe('spoolmanager');
		expect(detect(['brand', 'material', 'color', 'initial_weight_g'])).toBe('rollcall');
		expect(detect(['Maker', 'Type', 'Colour'])).toBe('other');
	});
});

describe('Spoolman', () => {
	const f = readFile('spools.csv', SPOOLMAN_CSV);
	const out = convert('spoolman', f.rows);

	it('maps a spool, working out what is left', () => {
		expect(out[0]).toMatchObject({
			brand: 'Elegoo',
			material: 'PLA',
			product: 'Matte Black',
			color: 'Black',
			color_hex: '#1E1E1E',
			diameter_mm: '1.75',
			initial_weight_g: '1000',
			remaining_weight_g: '599.5',
			tare_weight_g: '180',
			purchase_price: '19.99',
			location: 'Shelf A',
			lot_number: 'L123',
			notes: 'Half used',
			status: 'active'
		});
	});

	it('keeps archived and multi-color spools, and the export guard off text', () => {
		expect(out[1]).toMatchObject({
			status: 'archived',
			color_hexes: '#FF0000;#0000FF',
			tare_weight_g: '170',
			purchase_price: '22.5',
			remaining_weight_g: '0',
			notes: '=SUM(1)'
		});
	});

	it('fills in a vendor and color it lacks, and leaves a new spool sealed', () => {
		expect(out[2]).toMatchObject({
			brand: 'Generic',
			color: 'Unknown',
			initial_weight_g: '750',
			remaining_weight_g: '750',
			status: 'sealed'
		});
	});
});

describe('OctoPrint SpoolManager', () => {
	const csv = [
		'"Spool Name","Color Name","Color Code [hex]","Vendor","Material","Serialnumber","Density [g/cm3]","Diameter [mm]","Total weight [g]","Spool weight [g]","Used weight [g]","Purchased from","Purchased on [dd.mm.yyyy]","Cost","Cost unit","Note"',
		'"Galaxy","Galaxy Black","#101010","Prusament","PETG","SN-1","1.27","1.75","1000.0","200","250.0","Prusa","03.02.2025 00:00","24.99","€","Nice"',
		'"Spare","-","-","-","PLA","-","-","-","750","-","-","-","-","-","$","-"'
	].join('\n');
	const out = convert('spoolmanager', readFile('x.csv', csv).rows);

	it('maps its columns, dates and currency signs', () => {
		expect(out[0]).toMatchObject({
			brand: 'Prusament',
			material: 'PETG',
			product: 'Galaxy',
			color: 'Galaxy Black',
			color_hex: '#101010',
			initial_weight_g: '1000',
			remaining_weight_g: '750',
			tare_weight_g: '200',
			purchase_price: '24.99',
			currency: 'EUR',
			purchase_date: '2025-02-03',
			vendor: 'Prusa',
			notes: 'Nice · Serial number SN-1',
			status: 'active'
		});
	});

	it('treats - as empty', () => {
		expect(out[1]).toMatchObject({
			brand: 'Generic',
			color: 'Unknown',
			currency: 'USD',
			status: 'sealed'
		});
		expect(out[1].notes).toBeUndefined();
	});
});

describe('any other file', () => {
	it('guesses which column is which, and copies what you map', () => {
		const headers = ['Maker', 'Type', 'Colour', 'Hex', 'Net weight (g)', 'Left (g)', 'Where'];
		const map = guessMapping(headers);
		expect(map).toMatchObject({
			brand: 'Maker',
			material: 'Type',
			color: 'Colour',
			color_hex: 'Hex',
			initial_weight_g: 'Net weight (g)',
			remaining_weight_g: 'Left (g)',
			location: 'Where'
		});
		const out = convert(
			'other',
			[{ Maker: 'Sunlu', Type: 'PLA', Colour: 'Red', 'Net weight (g)': '1000', Where: '' }],
			map
		);
		expect(out).toEqual([
			{ brand: 'Sunlu', material: 'PLA', color: 'Red', initial_weight_g: '1000' }
		]);
	});

	it('works out the status from the weights when the file has none', () => {
		const map = {
			brand: 'B',
			material: 'M',
			color: 'C',
			initial_weight_g: 'W',
			remaining_weight_g: 'L'
		};
		const row = (L: string) => ({ B: 'Sunlu', M: 'PLA', C: 'Red', W: '1000', L });
		expect(convert('other', [row('640')], map)[0].status).toBe('active');
		expect(convert('other', [row('0')], map)[0].status).toBe('empty');
		expect(convert('other', [row('')], map)[0].status).toBeUndefined();
		const own = { ...map, status: 'S' };
		expect(convert('other', [{ ...row('640'), S: 'drying' }], own)[0].status).toBe('drying');
	});

	it('writes the columns Rollcall reads, quoting where needed', () => {
		expect(
			toCsv([{ brand: 'A, B', material: 'PLA', color: 'Say "red"', initial_weight_g: '1000' }])
		).toBe('brand,material,color,initial_weight_g\n"A, B",PLA,"Say ""red""",1000\n');
	});
});
