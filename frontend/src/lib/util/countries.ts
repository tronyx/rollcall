// Countries by their two-letter code (ISO 3166-1), named in English by the
// browser, and what their address parts are called.

const CODES =
	'AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS XK YE YT ZA ZM ZW'.split(
		' '
	);

let names: Intl.DisplayNames | null = null;

/** The country's English name, or the code itself if the browser has none. */
export function countryName(code: string): string {
	try {
		names ??= new Intl.DisplayNames(['en'], { type: 'region' });
		return names.of(code.toUpperCase()) ?? code;
	} catch {
		return code;
	}
}

export type Country = { code: string; name: string };

/** Every country, by name. */
export function countries(): Country[] {
	return CODES.map((code) => ({ code, name: countryName(code) })).sort((a, b) =>
		a.name.localeCompare(b.name)
	);
}

/** Countries whose name or code starts a word with what was typed. */
export function searchCountries(list: Country[], q: string): Country[] {
	const t = q.trim().toLowerCase();
	if (!t) return list;
	return list.filter(
		(c) =>
			c.code.toLowerCase() === t ||
			c.name
				.toLowerCase()
				.split(/[\s,()-]+/)
				.some((w) => w.startsWith(t)) ||
			c.name.toLowerCase().startsWith(t)
	);
}

/** What a country calls the region and the postal code of an address. */
export function addressParts(code: string | null | undefined): { region: string; postal: string } {
	switch ((code ?? '').toUpperCase()) {
		case 'US':
			return { region: 'State', postal: 'ZIP code' };
		case 'CA':
			return { region: 'Province', postal: 'Postal code' };
		case 'GB':
			return { region: 'County', postal: 'Postcode' };
		case 'AU':
			return { region: 'State', postal: 'Postcode' };
		case 'IE':
			return { region: 'County', postal: 'Eircode' };
		default:
			return { region: 'State or region', postal: 'Postal code' };
	}
}
