//! Brand names from domains and canonical spelling of known brands, and
//! [`BrandIndex`]: finding a brand's name in the text read off a label.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};

/// (alias substring in lowercase, canonical name, store domains)
const KNOWN: &[(&str, &str, &[&str])] = &[
    (
        "bambu",
        "Bambu Lab",
        &[
            "bambulab.com",
            "store.bambulab.com",
            "us.store.bambulab.com",
        ],
    ),
    ("prusament", "Prusament", &["prusa3d.com", "prusament.com"]),
    (
        "polymaker",
        "Polymaker",
        &["polymaker.com", "us.polymaker.com"],
    ),
    ("esun", "eSUN", &["esun3d.com", "esun3dstore.com"]),
    ("hatchbox", "HATCHBOX", &["hatchbox3d.com"]),
    ("sunlu", "SUNLU", &["sunlu.com", "store.sunlu.com"]),
    ("elegoo", "ELEGOO", &["elegoo.com", "us.elegoo.com"]),
    ("overture", "OVERTURE", &["overture3d.com"]),
    (
        "creality",
        "Creality",
        &["creality.com", "store.creality.com"],
    ),
    (
        "anycubic",
        "Anycubic",
        &["anycubic.com", "store.anycubic.com"],
    ),
    ("inland", "Inland", &[]),
    ("eryone", "ERYONE", &["eryone3d.com"]),
    ("protopasta", "Proto-pasta", &["proto-pasta.com"]),
    ("proto-pasta", "Proto-pasta", &[]),
    ("atomic", "Atomic Filament", &["atomicfilament.com"]),
    ("fiberlogy", "Fiberlogy", &["fiberlogy.com"]),
    ("fillamentum", "Fillamentum", &["fillamentum.com"]),
    ("3djake", "3DJake", &["3djake.com"]),
    ("kingroon", "Kingroon", &["kingroon.com"]),
    ("jayo", "JAYO", &[]),
    ("geeetech", "Geeetech", &["geeetech.com"]),
    ("amolen", "AMOLEN", &["amolen.com"]),
    ("siraya", "Siraya Tech", &["siraya.tech"]),
    ("matterhackers", "MatterHackers", &[]),
];

/// Brand for a store domain, e.g. `us.store.bambulab.com` → "Bambu Lab".
pub fn from_host(host: &str) -> Option<&'static str> {
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    KNOWN.iter().find_map(|(_, canon, domains)| {
        domains
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
            .then_some(*canon)
    })
}

/// Normalizes spelling ("bambu lab" → "Bambu Lab"); unknown brands pass through trimmed.
pub fn canonicalize(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    // Amazon bylines: "Visit the SUNLU Store", "Brand: SUNLU".
    let cleaned = lower
        .trim_start_matches("visit the ")
        .trim_end_matches(" store")
        .trim_start_matches("brand:")
        .trim();
    KNOWN
        .iter()
        .find(|(alias, _, _)| cleaned.contains(alias))
        .map(|(_, canon, _)| canon.to_string())
        .unwrap_or_else(|| {
            let original = raw.trim();
            let start = original.len()
                - original
                    .trim_start_matches(|c: char| c.is_whitespace())
                    .len();
            // Keep the user's casing but strip the same prefixes/suffixes.
            let s = &original[start..];
            let s = strip_ci_prefix(s, "visit the ");
            let s = strip_ci_suffix(s, " store");
            strip_ci_prefix(s, "brand:").trim().to_string()
        })
}

/// The known brand `text` names first (used on titles). Later ones are often
/// what it works with ("SUNLU PETG, suitable for Bambu Lab").
pub fn find_in_text(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    KNOWN
        .iter()
        .filter(|(alias, _, _)| alias.len() >= 4)
        .filter_map(|(alias, canon, _)| Some((lower.find(alias)?, *canon)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, canon)| canon)
}

/// The known brand that `text` starts with, as a whole word.
pub fn at_start(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    KNOWN
        .iter()
        .filter(|(alias, _, _)| alias.len() >= 4)
        .find(|(alias, _, _)| {
            lower
                .strip_prefix(alias)
                .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        })
        .map(|(_, canon, _)| *canon)
}

/// Names that are words a label prints for something else ("PLA Basic",
/// "Made in China", "Generic"), in lowercase. A catalog brand called one
/// of these, or only color words and these, is never looked for.
const STOP_WORDS: &[&str] = &[
    "basic",
    "basics",
    "generic",
    "unknown",
    "other",
    "made",
    "china",
    "new",
    "pla",
    "petg",
    "abs",
    "asa",
    "tpu",
    "pet",
    "nylon",
    "filament",
    "filaments",
    "premium",
    "pro",
    "plus",
    "silk",
    "matte",
    "print",
    "printing",
    "printer",
    "temp",
    "weight",
    "net",
    "diameter",
    "nozzle",
    "bed",
    "spool",
    "refill",
    "color",
    "colour",
    "the",
    "and",
    "for",
    "with",
    "high",
    "speed",
    "tough",
    "code",
    "dry",
    "drying",
    "lot",
    "batch",
    // Catalog brands that are ordinary words ("Nebula Purple", "Closing
    // the bag", "Island Blue").
    "nebula",
    "mosaic",
    "fusion",
    "spectrum",
    "insignia",
    "ambrosia",
    "island",
    "closing",
];

/// Names shorter than this (once only letters and digits are kept) are
/// never looked for: "3D" or "XY" turn up on labels by chance.
const MIN_KEY_CHARS: usize = 3;

/// The most words of the text one name is read from: a name the catalog
/// writes as one word may be printed as two ("Mars Work").
const MAX_WORDS: usize = 5;

/// Brand names to find in a label's text: the filament catalog's (every
/// source) and the fixed list above, the catalog's spelling first.
/// Built once for each catalog loaded; see `Catalog::brands`.
#[derive(Debug, Default)]
pub struct BrandIndex {
    /// Each name by its [`key`].
    by_key: HashMap<String, String>,
}

static FIXED: LazyLock<Arc<BrandIndex>> = LazyLock::new(|| Arc::new(BrandIndex::new([])));

impl BrandIndex {
    /// The index of `names`, in order of preference (the first spelling of
    /// a name wins), then of the fixed list's names and aliases. Names too
    /// short or too common to tell from other words are left out.
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut by_key = HashMap::new();
        let known = KNOWN
            .iter()
            .flat_map(|(alias, canon, _)| [(*canon, *canon), (*alias, *canon)]);
        for (spelled, name) in names.into_iter().map(|n| (n, n)).chain(known) {
            let name = name.trim();
            let k = key(spelled);
            if k.chars().count() < MIN_KEY_CHARS || is_common(spelled) {
                continue;
            }
            by_key.entry(k).or_insert_with(|| name.to_string());
        }
        Self { by_key }
    }

    /// The fixed list alone: for when the catalog isn't loaded.
    pub fn fixed() -> Arc<BrandIndex> {
        FIXED.clone()
    }

    /// The brand named in `text`, in its index spelling: the first name
    /// found as whole words (the brand comes before the printers it fits),
    /// the longest of those starting at one word ("Bambu Lab" over
    /// "Bambu"), ignoring case and the spaces and hyphens in it
    /// ("MARSWORK", "Mars Work" and "Mars-Work" are MarsWork). A name never
    /// runs across a line or a " | " between columns.
    pub fn find_in_text(&self, text: &str) -> Option<&str> {
        let words = words(text);
        for i in 0..words.len() {
            let mut best: Option<&str> = None;
            let mut k = String::new();
            for j in i..words.len().min(i + MAX_WORDS) {
                if j > i && !joins(&text[words[j - 1].1..words[j].0]) {
                    break;
                }
                k.extend(
                    text[words[j].0..words[j].1]
                        .chars()
                        .flat_map(char::to_lowercase),
                );
                if let Some(name) = self.by_key.get(&k) {
                    best = Some(name);
                }
            }
            if best.is_some() {
                return best;
            }
        }
        self.near_logo(text)
    }

    /// A brand misread by one letter, as a stylised logo often is
    /// ("OMiKA3D" for MIKA3D): a word of at least [`LOGO_MIN_CHARS`] alone
    /// on a part of a line, one edit away from exactly one brand of at
    /// least [`FUZZY_MIN_CHARS`]. A word of letters only may only have a
    /// letter changed, as one added or lost makes too many ordinary words
    /// a brand ("Twinkle", "Reality"). A word with a digit may also hold
    /// the brand with a mark or two around it ([`inside_logo`]). Words a
    /// label prints for something else are never one.
    fn near_logo(&self, text: &str) -> Option<&str> {
        let mut found: Option<&str> = None;
        for part in text.lines().flat_map(|l| l.split('|')) {
            let words = words(part);
            if let [(start, end)] = words[..] {
                let word = &part[start..end];
                let k = key(word);
                if k.chars().count() < LOGO_MIN_CHARS
                    || !k.chars().any(char::is_alphabetic)
                    || is_common(word)
                {
                    continue;
                }
                let letters_only = k.chars().all(char::is_alphabetic);
                let has_digit = k.chars().any(|c| c.is_ascii_digit());
                let mut near: Vec<&str> = self
                    .by_key
                    .iter()
                    .filter(|(b, _)| {
                        b.chars().count() >= FUZZY_MIN_CHARS
                            && ((!letters_only || b.chars().count() == k.chars().count())
                                && within_one_edit(&k, b)
                                || has_digit && inside_logo(&k, b))
                    })
                    .map(|(_, name)| name.as_str())
                    .collect();
                near.sort_unstable();
                near.dedup();
                match near[..] {
                    [name] => match found {
                        Some(f) if f != name => return None,
                        _ => found = Some(name),
                    },
                    [_, _, ..] => return None,
                    [] => {}
                }
            }
        }
        found
    }

    /// How many names it has.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether it has no names.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

/// The shortest name, and word, a one-letter slip is forgiven in.
const FUZZY_MIN_CHARS: usize = 5;

/// The shortest word read as a logo a letter off.
const LOGO_MIN_CHARS: usize = 6;

/// The most characters a word holding a logo has besides it: the marks
/// of the logo's graphic ("SO" for MIKA3D's cube).
const LOGO_EXTRA_CHARS: usize = 2;

/// The fewest letters of a brand found inside a word: one of mostly
/// digits ("123-3D") turns up in lot numbers and codes.
const LOGO_INSIDE_MIN_LETTERS: usize = 4;

/// Characters the OCR model takes for one another, in lowercase: "1"
/// for "I", "0" for "O", and the D of a logo for a 1. "rn" for "m" is
/// handled apart.
const CONFUSABLE: &[&str] = &["1il", "0odq", "5s", "8b", "2z", "6g", "d1"];

fn confusable(a: char, b: char) -> bool {
    CONFUSABLE.iter().any(|g| g.contains(a) && g.contains(b))
}

/// Whether a logo `word` (a [`key`]) holds `brand` (a key) with a mark or
/// two around it, and at most one character of it misread: a letter as
/// any other letter, or either as a character the OCR model confuses it
/// with ("somika31": "so", then "mika3d" with its D read as a 1; at other
/// sizes the D is an I or an H). Only a brand with a digit, like the logos the model
/// misreads so, and [`LOGO_INSIDE_MIN_LETTERS`]; and only in a word with
/// a digit, every one of them inside the brand: a word of letters only
/// holds names by chance ("Twinkle" holds "Winkle", "MACH1NE" "Machi"),
/// and a digit beside the brand makes it part of a code.
fn inside_logo(word: &str, brand: &str) -> bool {
    if !word.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let brand: Vec<char> = brand.chars().collect();
    if brand.iter().filter(|c| c.is_alphabetic()).count() < LOGO_INSIDE_MIN_LETTERS
        || !brand.iter().any(char::is_ascii_digit)
    {
        return false;
    }
    // The word as read, then with each "rn" read back as the "m" it was
    // (that is its one misread character).
    let mut readings = vec![(word.chars().collect::<Vec<char>>(), false)];
    for (i, _) in word.match_indices("rn") {
        let fixed = format!("{}m{}", &word[..i], &word[i + 2..]);
        readings.push((fixed.chars().collect(), true));
    }
    readings.iter().any(|(w, fixed)| {
        let extra = w.len().saturating_sub(brand.len());
        if w.len() <= brand.len() || extra > LOGO_EXTRA_CHARS {
            return false;
        }
        (0..=extra).any(|start| {
            let end = start + brand.len();
            if w[..start].iter().chain(&w[end..]).any(char::is_ascii_digit) {
                return false;
            }
            let mut misread = w[start..end].iter().zip(&brand).filter(|(a, b)| a != b);
            match (misread.next(), misread.next()) {
                (None, _) => true,
                // A letter may be read as any letter (the brand's digits
                // already pin it down), a digit only as one it looks like.
                (Some((&a, &b)), None) => {
                    !fixed && (confusable(a, b) || (a.is_alphabetic() && b.is_alphabetic()))
                }
                _ => false,
            }
        })
    })
}

/// Whether `a` becomes `b` by changing, adding or removing one character
/// (or none).
fn within_one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if long.len() - short.len() > 1 {
        return false;
    }
    let same_start = short
        .iter()
        .zip(long.iter())
        .take_while(|(x, y)| x == y)
        .count();
    if short.len() == long.len() {
        short[same_start..]
            .iter()
            .skip(1)
            .eq(long[same_start..].iter().skip(1))
    } else {
        short[same_start..]
            .iter()
            .eq(long[same_start..].iter().skip(1))
    }
}

/// A name as it's compared: its letters and digits, in lowercase.
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A name that is only words a label uses for something else: the stop
/// words and color names ("Basic", "Generic", "Jade White").
fn is_common(name: &str) -> bool {
    let text = name.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.is_empty()
        || STOP_WORDS.contains(&key(name).as_str())
        || super::colors::is_known(name)
        || words
            .iter()
            .all(|w| STOP_WORDS.contains(w) || super::colors::hex_for(w).is_some())
}

/// The words of `text`: each run of letters and digits, by byte range.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// Whether what's between two words can be inside a name: spaces,
/// hyphens and the like, but not a line break or a " | ".
fn joins(between: &str) -> bool {
    between
        .chars()
        .all(|c| matches!(c, ' ' | '\t' | '-' | '_' | '.' | '\'' | '’' | '&'))
}

fn strip_ci_prefix<'a>(s: &'a str, p: &str) -> &'a str {
    match s.get(..p.len()) {
        Some(head) if head.eq_ignore_ascii_case(p) => &s[p.len()..],
        _ => s,
    }
}

fn strip_ci_suffix<'a>(s: &'a str, p: &str) -> &'a str {
    match s
        .len()
        .checked_sub(p.len())
        .and_then(|i| s.get(i..).map(|t| (i, t)))
    {
        Some((i, tail)) if tail.eq_ignore_ascii_case(p) => &s[..i],
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_and_names() {
        assert_eq!(from_host("us.store.bambulab.com"), Some("Bambu Lab"));
        assert_eq!(from_host("www.prusa3d.com"), Some("Prusament"));
        assert_eq!(from_host("amazon.com"), None);
        assert_eq!(canonicalize("Visit the SUNLU Store"), "SUNLU");
        assert_eq!(canonicalize("bambu lab"), "Bambu Lab");
        assert_eq!(canonicalize("Brand: Acme Filaments"), "Acme Filaments");
        assert_eq!(
            find_in_text("HATCHBOX PLA 3D Printer Filament"),
            Some("HATCHBOX")
        );
    }

    fn index() -> BrandIndex {
        BrandIndex::new([
            "MarsWork",
            "GIANTARM",
            "Bambu",
            "Bambu Lab",
            "Das Filament",
            "Basic",
            "PLA",
            "Generic",
            "Red",
            "Made",
            "3D",
            "Ab",
        ])
    }

    #[test]
    fn catalog_names_are_found_as_whole_words_in_any_case_or_spacing() {
        let i = index();
        for text in [
            "MARSWORK Basic",
            "MarsWork PLA Basic Red",
            "Mars Work PLA",
            "mars-work pla",
            "PLA | marswork",
        ] {
            assert_eq!(i.find_in_text(text), Some("MarsWork"), "{text}");
        }
        assert_eq!(i.find_in_text("GiantArm Silk"), Some("GIANTARM"));
        assert_eq!(i.find_in_text("DAS FILAMENT PETG"), Some("Das Filament"));
        for text in [
            "Our MarsWorks PLA spool is red",
            "SuperMarsWork",
            "Mars\nWork",
            "Mars | Work",
            "Basic Red PLA",
            "Generic PLA Made in China",
            "3D Ab",
        ] {
            assert_eq!(i.find_in_text(text), None, "{text}");
        }
    }

    #[test]
    fn the_longest_name_wins() {
        let i = index();
        assert_eq!(i.find_in_text("Bambu Lab PLA Basic"), Some("Bambu Lab"));
        assert_eq!(i.find_in_text("PLA by Bambu"), Some("Bambu"));
    }

    /// Between names at different places, the first on the label: the
    /// brand is printed before the printers it fits.
    #[test]
    fn the_first_name_on_the_label_wins() {
        let i = BrandIndex::new(["SUNLU", "Creality", "Anycubic", "GIANTARM"]);
        assert_eq!(
            i.find_in_text("SUNLU PLA 1.75mm\nCompatible with Creality, Anycubic"),
            Some("SUNLU")
        );
        assert_eq!(
            i.find_in_text("Bambu PLA, refill for GIANTARM"),
            Some("Bambu Lab")
        );
    }

    /// Catalog brands that are ordinary words never are one on a label.
    #[test]
    fn catalog_brands_that_are_ordinary_words() {
        let i = BrandIndex::new([
            "Nebula",
            "Mosaic",
            "Fusion",
            "Spectrum",
            "Insignia",
            "Ambrosia",
            "The Filament",
        ]);
        for text in [
            "eSUN PLA+\nNebula Purple",
            "Mosaic Fusion Spectrum",
            "Insignia Ambrosia",
            "Keep the filament dry",
        ] {
            assert_ne!(
                i.find_in_text(text).map(|b| b != "eSUN"),
                Some(true),
                "{text}"
            );
        }
        assert_eq!(i.find_in_text("eSUN PLA+\nNebula Purple"), Some("eSUN"));
    }

    #[test]
    fn common_label_words_are_never_brands() {
        let i = BrandIndex::new(STOP_WORDS.iter().copied().chain(["Black", "Jade White"]));
        assert_eq!(i.find_in_text("Basic PLA Black Made in China"), None);
        assert!(i.find_in_text("Jade White").is_none());
    }

    #[test]
    fn the_fixed_list_is_the_fallback() {
        let i = BrandIndex::fixed();
        assert_eq!(i.find_in_text("eSUN\nPLA+"), Some("eSUN"));
        assert_eq!(i.find_in_text("SUNLU PETG"), Some("SUNLU"));
        assert_eq!(i.find_in_text("Bambu PLA Basic"), Some("Bambu Lab"));
        assert_eq!(i.find_in_text("MarsWork PLA"), None);
        // The catalog's spelling comes first; the fixed list still adds
        // what the catalog lacks.
        let i = BrandIndex::new(["Esun"]);
        assert_eq!(i.find_in_text("ESUN PLA+"), Some("Esun"));
        assert_eq!(i.find_in_text("HATCHBOX PLA"), Some("HATCHBOX"));
    }

    /// A logo the OCR model misread by one letter ("OMiKA3D": a swirl
    /// read as an O) is still the brand, when it stands alone on a short
    /// line and only one brand is that close.
    #[test]
    fn a_logo_one_letter_off_is_the_brand() {
        let i = BrandIndex::new(["MIKA3D", "Elegoo", "Polymaker", "Amolen", "Amolin"]);
        assert_eq!(
            i.find_in_text("OMiKA3D | T | D\nSilk Lime Green"),
            Some("MIKA3D")
        );
        assert_eq!(i.find_in_text("C\nMIKA3O\nPLA"), Some("MIKA3D"));
        assert_eq!(i.find_in_text("Polymaket"), Some("Polymaker"));
        for text in [
            // Two brands one letter away.
            "Amolan",
            // Too short to tell.
            "MIKA PLA",
            // Two letters off.
            "SOMLKA3I",
            // A word on a long line is prose or specs, not a logo.
            "Store your Elegoa spool somewhere dry",
            // Words a label prints for something else.
            "Silk Lime Green\nPLA Filament",
            "Diameter: 1.75mm\nNet Weight: 1KG/Spool",
            // A logo is a word alone.
            "Polymaket PLA",
        ] {
            assert_eq!(i.find_in_text(text), None, "{text}");
        }
        // Ordinary words one letter from a catalog brand: a word of
        // letters only may have one letter changed, not added or lost.
        let i = BrandIndex::new(["Inland", "Winkle", "Closin", "Creality", "Mosaic"]);
        for text in [
            "Island", "Twinkle", "Wrinkle", "Closing", "Reality", "Mosaics",
        ] {
            assert_eq!(i.find_in_text(text), None, "{text}");
        }
    }

    /// A logo read with a stray mark before it and a letter taken for a
    /// digit ("SOMiKA31": the cube read as "SO", the D as a 1) still holds
    /// the brand, when only one brand fits it that way.
    #[test]
    fn a_logo_inside_a_longer_misread_word() {
        let i = BrandIndex::new([
            "Mika3D",
            "MIKA3D",
            "Polymaker",
            "SUNLU",
            "eSUN 3D",
            "123-3D",
            "Winkle",
            "Inland",
            "Creality",
            "GIANTARM",
            "Machi",
        ]);
        for text in [
            "SOMiKA31 | U\nL | 3\n#n\nSilk Lime Green",
            "SOMiKA31 | U | L | 3",
            "CMIKA3O",
            "SOMIKA3D",
            // "m" read as "rn".
            "SORNIKA3D",
            // The D read as another letter: the same photo at other sizes.
            "SOMiKA3I | T",
            "SOMiKA3H | PE\nEA\nB\nPLA Filament",
        ] {
            assert_eq!(i.find_in_text(text), Some("Mika3D"), "{text}");
        }
        for text in [
            // A word of letters only: a brand inside it is by chance.
            "Twinkle",
            "SuperMarsWork",
            "Glossy",
            // A brand without a digit is a word of its own ("MACHINE"
            // with its I read as a 1 holds the brand Machi).
            "MACH1NE",
            "P0LYMAKERS",
            // A digit outside the brand: the brand is part of a code.
            "TWINKLE3",
            "12SUNLU",
            "SUNLU88",
            "B2SUNLU",
            // Too much else in the word.
            "ESUN3DPRO",
            "MIKA3D2024",
            // A letter read as a digit OCR doesn't take it for, or two
            // characters changed.
            "SOMiKA32",
            "SOMLKA31",
            "ISLAND3",
            // A brand of mostly digits turns up in codes.
            "B1233D7",
            "AB1233D",
            // Lot numbers and barcodes off the real labels.
            "BTBG048BJ",
            "850069227661",
            "700-001-1587",
            // Not alone on its part of the line.
            "Keep SOMiKA31 dry",
        ] {
            assert_eq!(i.find_in_text(text), None, "{text}");
        }
        // Two brands that fit are neither.
        let i = BrandIndex::new(["Mika3D", "Mika31"]);
        assert_eq!(i.find_in_text("SOMiKA31"), None);
    }
}
