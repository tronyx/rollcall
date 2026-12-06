//! Material codes: how one is written, and what Rollcall can tell about a
//! material from its code alone. The list of materials is in the database
//! (`materials`), where anyone adds one by using it; this is what a new one
//! starts from.

use crate::scraper::heuristics;
use rust_decimal::Decimal;

/// The longest code, which fits the column on every database.
pub const MAX_CODE_LEN: usize = 24;

/// The codes Rollcall ships with, so a name that is one of them is taken as
/// it stands ("PA6-CF" stays PA6-CF and isn't read as PA-CF).
const SHIPPED: &[&str] = &[
    "PLA",
    "PLA+",
    "PLA-SILK",
    "PLA-MATTE",
    "PLA-CF",
    "PETG",
    "PETG-CF",
    "PCTG",
    "PET",
    "PET-CF",
    "ABS",
    "ABS-GF",
    "ASA",
    "ASA-CF",
    "TPU",
    "TPE",
    "PA",
    "PA6",
    "PA12",
    "PA-CF",
    "PA6-CF",
    "PA6-GF",
    "PA12-CF",
    "PAHT-CF",
    "PPA-CF",
    "PC",
    "PC-ABS",
    "PC-CF",
    "PP",
    "PP-CF",
    "PP-GF",
    "PPS",
    "PPS-CF",
    "PVB",
    "BVOH",
    "HIPS",
    "PVA",
];

/// A material code as Rollcall stores it: capitals, digits, `+` and `-`,
/// starting with a letter or digit ("petg cf" is PETG-CF). `None` when the
/// text can't be a code.
pub fn normalize_code(input: &str) -> Option<String> {
    let mut code = String::new();
    for c in input.trim().chars() {
        match c {
            c if c.is_ascii_alphanumeric() || c == '+' => code.push(c.to_ascii_uppercase()),
            // Spaces and the like between parts become one dash.
            ' ' | '\t' | '-' | '_' | '/' => {
                if !code.ends_with('-') {
                    code.push('-');
                }
            }
            _ => return None,
        }
    }
    let code = code.trim_matches('-');
    let starts_well = code
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    (starts_well && code.len() <= MAX_CODE_LEN).then(|| code.to_string())
}

/// The material a name from a catalog, a file or a product page means:
/// one of the shipped codes when it is one, else what its words say
/// ("Polycarbonate", "Silk PLA"), else the name itself when it is short
/// enough to be a code ("PEEK"). `None` when it says nothing usable.
pub fn from_text(text: &str) -> Option<String> {
    let code = normalize_code(text);
    if let Some(c) = &code
        && SHIPPED.contains(&c.as_str())
    {
        return code;
    }
    if let Some(found) = heuristics::detect_material(text) {
        return Some(found.to_string());
    }
    code.filter(|c| c.len() <= 12)
}

/// The material a cell of a file means, where people write codes: the code
/// as written when it can be one ("PLA-WOOD" stays PLA-WOOD, new or not),
/// a plain name as its code ("Nylon" is PA), and anything longer by its
/// words ("Polylactic Acid (PLA)").
pub fn from_code(text: &str) -> Option<String> {
    match normalize_code(text) {
        Some(code) => Some(match code.as_str() {
            "NYLON" => "PA".to_string(),
            "POLYCARBONATE" => "PC".to_string(),
            "POLYPROPYLENE" => "PP".to_string(),
            _ => code,
        }),
        None => heuristics::detect_material(text).map(String::from),
    }
}

/// The family a code belongs to, which the material filter groups by:
/// PLA+ and PLA-CF are PLA, PCTG is PETG, PA6-CF is PA. A code Rollcall
/// can't place is its own family, without what follows the first dash.
pub fn guess_family(code: &str) -> String {
    let base = code.split('-').next().unwrap_or(code).trim_end_matches('+');
    let digits_after = |prefix: &str| {
        base.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    };
    match base {
        b if b.starts_with("PLA") => "PLA",
        "PETG" | "PCTG" | "PET" | "PETT" | "CPE" => "PETG",
        "ABS" | "MABS" => "ABS",
        "ASA" => "ASA",
        "TPU" | "TPE" | "TPC" | "TPEE" | "PEBA" | "FLEX" => "TPU",
        "PA" | "PAHT" | "PPA" | "NYLON" => "PA",
        _ if digits_after("PA") => "PA",
        "PC" => "PC",
        "PVA" | "BVOH" => "PVA",
        "" => code,
        other => other,
    }
    .to_string()
}

/// Whether a code names a filled material that wears a brass nozzle:
/// carbon or glass fibre ("PA6-CF", "PP-GF30").
pub fn guess_abrasive(code: &str) -> bool {
    code.split('-').skip(1).any(|part| {
        ["CF", "GF"].iter().any(|fill| {
            part.strip_prefix(fill)
                .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
        })
    })
}

/// A typical density for a family, in g/cm³, for a new material when the
/// list has no material of that family to copy from.
pub fn typical_density(family: &str) -> Option<Decimal> {
    let hundredths = match family {
        "PLA" => 124,
        "PETG" => 127,
        "ABS" => 104,
        "ASA" => 107,
        "TPU" => 121,
        "PA" => 114,
        "PC" => 120,
        "PP" => 90,
        "PPS" => 135,
        "PVB" => 108,
        "PVA" => 123,
        "HIPS" => 104,
        _ => return None,
    };
    Some(Decimal::new(hundredths, 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_normalized() {
        for (input, code) in [
            ("petg", "PETG"),
            (" PLA+ ", "PLA+"),
            ("petg cf", "PETG-CF"),
            ("PA6_CF", "PA6-CF"),
            ("pc / abs", "PC-ABS"),
            ("-PPS-", "PPS"),
            ("PP-GF30", "PP-GF30"),
        ] {
            assert_eq!(normalize_code(input).as_deref(), Some(code), "{input:?}");
        }
        for bad in [
            "",
            "  ",
            "+PLA",
            "PLA (silk)",
            "PLA™",
            "P.E.T",
            &"X".repeat(25),
        ] {
            assert_eq!(normalize_code(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn names_become_codes() {
        for (text, code) in [
            ("PLA", Some("PLA")),
            ("pctg", Some("PCTG")),
            // A shipped code is taken as written, not as its nearest relative.
            ("PA6-CF", Some("PA6-CF")),
            ("TPE", Some("TPE")),
            // Words are read.
            ("Polycarbonate", Some("PC")),
            ("Nylon", Some("PA")),
            ("Silk PLA", Some("PLA-SILK")),
            ("Polylactic Acid (PLA)", Some("PLA")),
            // Short and unknown: a new code.
            ("PEEK", Some("PEEK")),
            ("pekk cf", Some("PEKK-CF")),
            // Too long to be a code, and no material in it.
            ("Engineering thermoplastic", None),
            ("", None),
        ] {
            assert_eq!(from_text(text).as_deref(), code, "{text:?}");
        }
    }

    #[test]
    fn cells_are_codes_first() {
        for (text, code) in [
            ("pla-wood", Some("PLA-WOOD")),
            ("PA6-CF", Some("PA6-CF")),
            ("peek", Some("PEEK")),
            ("Nylon", Some("PA")),
            ("Polycarbonate", Some("PC")),
            ("Polylactic Acid (PLA)", Some("PLA")),
            ("Filament (unknown)", None),
        ] {
            assert_eq!(from_code(text).as_deref(), code, "{text:?}");
        }
    }

    #[test]
    fn families_and_fillers() {
        for (code, family) in [
            ("PLA", "PLA"),
            ("PLA+", "PLA"),
            ("PLA-WOOD", "PLA"),
            ("PCTG", "PETG"),
            ("PET-CF", "PETG"),
            ("ABS-GF", "ABS"),
            ("ASA-CF", "ASA"),
            ("TPE", "TPU"),
            ("PA6-CF", "PA"),
            ("PA612", "PA"),
            ("PAHT-CF", "PA"),
            ("PPA-CF", "PA"),
            ("PC-ABS", "PC"),
            ("BVOH", "PVA"),
            ("PPS-CF", "PPS"),
            ("PP", "PP"),
            ("PEEK-CF", "PEEK"),
            ("HIPS", "HIPS"),
        ] {
            assert_eq!(guess_family(code), family, "{code}");
        }
        for code in ["PLA-CF", "PA6-GF", "PP-GF30", "PETG-CF15"] {
            assert!(guess_abrasive(code), "{code}");
        }
        for code in ["PLA", "PCTG", "CF", "PC-ABS", "PLA-GFX"] {
            assert!(!guess_abrasive(code), "{code}");
        }
        assert_eq!(typical_density("PP"), Some(Decimal::new(90, 2)));
        assert_eq!(typical_density("PEEK"), None);
    }
}
