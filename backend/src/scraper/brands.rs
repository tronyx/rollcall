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

/// First known brand mentioned anywhere in `text` (used on titles).
pub fn find_in_text(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    KNOWN
        .iter()
        .filter(|(alias, _, _)| alias.len() >= 4)
        .find(|(alias, _, _)| lower.contains(alias))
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
    /// a brand ("Twinkle", "Reality"). Words a label prints for something
    /// else are never one.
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
                let mut near = self.by_key.iter().filter(|(b, _)| {
                    b.chars().count() >= FUZZY_MIN_CHARS
                        && (!letters_only || b.chars().count() == k.chars().count())
                        && within_one_edit(&k, b)
                });
                match (near.next(), near.next()) {
                    (Some((_, name)), None) => match found {
                        Some(f) if f != name => return None,
                        _ => found = Some(name),
                    },
                    (Some(_), Some(_)) => return None,
                    _ => {}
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
            "SOMiKA31",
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
}
