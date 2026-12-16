//! Turning the text read off a label photo (OCR) into filament fields.
//!
//! The text comes from [`super::ocr`]: one line per row of print, its
//! columns joined by [`COLUMN_GAP`], photos separated by a blank line. It
//! goes through the same parsers as a product page, after a small clean-up
//! for the way labels and OCR differ from web pages. A field that isn't on
//! the label stays empty: nothing is guessed from the material.

use super::{brands::BrandIndex, colors, draft::Draft, heuristics, ocr::COLUMN_GAP};
use regex::Regex;
use std::sync::LazyLock;

/// "Lot", "LOT No.", "Batch #", "Batch number:" and the code after it on
/// its line, in the next column too ("LOT | B2405-17").
static LOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:lot|batch)(?:[ \t]*(?:no\.?|number|#))?[ \t]*[:.|]?[ \t]*([A-Z0-9][A-Z0-9-]{2,})",
    )
    .expect("valid regex")
});
/// A line that is only a lot label ("LOT:", "Batch No."): its code is at
/// the start of the next line.
static LOT_ALONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[ \t]*(?:lot|batch)(?:[ \t]*(?:no\.?|number|#))?[ \t]*[:.]?[ \t]*$")
        .expect("valid regex")
});
/// A code at the start of a line.
static LOT_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[ \t]*([A-Z0-9][A-Z0-9-]{2,})").expect("valid regex"));
/// A weight, length or size ("1KG", "500G", "330M"): never a lot number.
static SIZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\d+(?:\.\d+)?(?:KG|G|MM|M|LBS?)$").expect("valid regex"));
/// A temperature, speed or drying label word. "Drying temperature" is one.
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:(?:dry(?:ing)?|bak(?:e|ing))\s+)?temp(?:erature)?s?\b|\b(?:speed|dry(?:ing)?|bak(?:e|ing))\b",
    )
    .expect("valid regex")
});
/// What may follow a label at the end of its line: a unit and a colon.
static LABEL_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\(?\s*(?:°|º|℃)?\s*C?\s*\)?)?\s*:?\s*$").expect("valid regex")
});
/// A letter O read in place of a zero: after a digit, before a digit or
/// anything that isn't a letter ("2O5", "6O C").
static O_FOR_ZERO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d)[oO](\d|[^\p{L}\d]|$)").expect("valid regex"));
/// A degree sign after a number, as the OCR model reads it: it has no "°",
/// so "°C" and "℃" come out as "?C", "'C", "\"C", "’C", "”C" or "*C"; "o"
/// and "O" are misreads too ("220oC"). "ºC", "° C" and "℃" are written
/// "°C". Only before a C that ends a word or is followed by a digit
/// ("55?C8 H"), so a "?" elsewhere stays one.
static DEGREE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(\d)[ \t]*(?:[*oO?'"’”º°][ \t]*[cC](\b|\d)|℃)"#).expect("valid regex")
});
/// Two temperatures with a dot or a dash between ("30°C.60°C",
/// "30°C -60°C"): a range, written the way the parsers read one.
static TEMP_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\d{2,3})°C[ \t]*[.\-–~][ \t]*(\d{2,3})°C").expect("valid regex")
});
/// A drying temperature and its hours with a dot or nothing between
/// ("55°C.8 H", "55°C8 H").
static TEMP_HOURS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{2,3})°C(?:[ \t]*\.[ \t]*)?(\d{1,2})[ \t]*(h|hrs?|hours?)\b")
        .expect("valid regex")
});

/// A rising °C range, labelled or not: a nozzle temperature when it's
/// within [`NOZZLE_C`] and nothing else names one.
static LONE_RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d{3})[ \t]*-[ \t]*(\d{3})[ \t]*°C").expect("valid regex"));
/// What only a nozzle can be heated to.
const NOZZLE_C: std::ops::RangeInclusive<i16> = 150..=350;
/// What a labelled nozzle temperature may be (PEEK prints near 400 °C).
const ANY_NOZZLE_C: std::ops::RangeInclusive<i16> = 150..=500;
/// What a bed is heated to.
const BED_C: std::ops::RangeInclusive<i16> = 0..=160;
/// A temperature and hours with a comma between ("55°C, 8 H"): drying, if
/// within [`DRYING_C`] and [`DRYING_H`], labelled or not.
static LONE_DRYING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{2})[ \t]*°C[ \t]*,[ \t]*(\d{1,2}(?:\.\d)?)[ \t]*(?:h|hrs?|hours?)\b")
        .expect("valid regex")
});
const DRYING_C: std::ops::RangeInclusive<i16> = 40..=90;
const DRYING_H: std::ops::RangeInclusive<f32> = 1.0..=48.0;

/// Words with a "+" between each, spaced or not: the colors of one
/// filament when they're all colors ("Red+ Yellow+Blue").
static PLUS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\p{L}+(?:[ \t]*\+[ \t]*\p{L}+)+\b").expect("valid regex"));

/// The most words a color line has; longer lines are sentences.
const COLOR_LINE_WORDS: usize = 4;

/// The fields found in `text`, and the lot number if there is one. The
/// brand is the first name in `brands` that the text has.
pub fn parse(text: &str, brands: &BrandIndex) -> (Draft, Option<String>) {
    let clean = clean(text);
    let mut d = heuristics::extract(&clean);
    // The kind may be on the next line ("Silk Lime Green" over "PLA
    // Filament"): a kind of the material found is taken from the lines read
    // as one.
    if let Some(code) = d.material_code.as_deref()
        && let Some(kind) = heuristics::detect_material(&clean.replace('\n', " "))
            .filter(|k| k.len() > code.len() && k.starts_with(code))
    {
        d.material_code = Some(kind.to_string());
    }
    // A labelled value that can't be its field's was read on the wrong
    // row: dropped rather than saved.
    let fits = |lo: Option<i16>, hi: Option<i16>, range: &std::ops::RangeInclusive<i16>| {
        lo.is_none_or(|v| range.contains(&v)) && hi.is_none_or(|v| range.contains(&v))
    };
    if !fits(d.nozzle_temp_min_c, d.nozzle_temp_max_c, &ANY_NOZZLE_C) {
        (d.nozzle_temp_min_c, d.nozzle_temp_max_c) = (None, None);
    }
    if !fits(d.bed_temp_min_c, d.bed_temp_max_c, &BED_C) {
        (d.bed_temp_min_c, d.bed_temp_max_c) = (None, None);
    }
    // A value that can only be one thing, its name misread or apart from
    // it ("Printing lemo | 190-230°C").
    if d.nozzle_temp_min_c.is_none()
        && let Some((lo, hi)) = LONE_RANGE.captures_iter(&clean).find_map(|c| {
            let (lo, hi): (i16, i16) = (c[1].parse().ok()?, c[2].parse().ok()?);
            (lo < hi && NOZZLE_C.contains(&lo) && NOZZLE_C.contains(&hi)).then_some((lo, hi))
        })
    {
        (d.nozzle_temp_min_c, d.nozzle_temp_max_c) = (Some(lo), Some(hi));
    }
    if d.drying_temp_c.is_none()
        && let Some((temp, hours)) = LONE_DRYING.captures_iter(&clean).find_map(|c| {
            let (temp, hours): (i16, f32) = (c[1].parse().ok()?, c[2].parse().ok()?);
            (DRYING_C.contains(&temp) && DRYING_H.contains(&hours)).then_some((temp, hours))
        })
    {
        d.drying_temp_c = Some(temp);
        d.drying_time_min = Some((hours * 60.0).round() as i32);
    }
    d.brand_name = brands.find_in_text(&clean).map(super::brands::canonicalize);
    // A short line names the color best; a longer line of specs
    // ("PLA+ 1.75mm 1KG COLD WHITE FILAMENT") is next. The columns of a
    // row are read apart.
    let parts = || {
        clean
            .lines()
            .flat_map(|l| l.split(COLUMN_GAP))
            .map(str::trim)
    };
    d.color_name = parts()
        .filter(|l| is_color_line(l))
        .chain(parts().filter(|l| is_spec_line(l, brands)))
        .find_map(colors::find_in_title)
        .map(|c| title_case(&c));
    (d, lot_number(text))
}

/// The first lot or batch code that has a digit in it and isn't a size, so
/// "a lot more" and "BATCH 1KG" aren't read as one: on its label's line,
/// or at the start of the next when the label is alone on its line.
fn lot_number(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines.iter().enumerate().find_map(|(i, line)| {
        let next = lines
            .get(i + 1)
            .filter(|_| LOT_ALONE.is_match(line))
            .and_then(|n| LOT_CODE.captures(n));
        LOT.captures_iter(line)
            .chain(next)
            .map(|c| c[1].to_string())
            .find(|v| v.chars().any(|c| c.is_ascii_digit()) && !SIZE.is_match(v))
    })
}

/// A line short enough to be a color name and not a sentence: no sentence
/// punctuation, no all-lowercase word that isn't a color, and not an
/// instruction ("Clear the nozzle" and "KEEP FROM WHITE HEAT" are
/// instructions, "COLD WHITE" a color).
fn is_color_line(line: &str) -> bool {
    line.split_whitespace().count() <= COLOR_LINE_WORDS && !is_prose(line) && !is_instruction(line)
}

/// A line too long to be only a color, but a list of the spool's specs
/// that may name it: not a sentence or an instruction, and with a
/// material, diameter, weight or brand on it. Shouting ("KEEP AWAY FROM
/// WHITE HOT SURFACES") has none of those.
fn is_spec_line(line: &str, brands: &BrandIndex) -> bool {
    line.split_whitespace().count() > COLOR_LINE_WORDS
        && !is_prose(line)
        && !is_instruction(line)
        && (heuristics::detect_material(line).is_some()
            || heuristics::detect_diameter(line).is_some()
            || heuristics::detect_weight_g(line).is_some()
            || brands.find_in_text(line).is_some())
}

/// Sentence punctuation, or an all-lowercase word that isn't a color.
fn is_prose(line: &str) -> bool {
    line.ends_with(['.', '!', '?'])
        || line.contains(". ")
        || line.split_whitespace().any(|w| {
            w.len() > 1 && w.chars().all(|c| c.is_lowercase()) && colors::hex_for(w).is_none()
        })
}

/// Words that start an instruction on a label ("Keep dry", "Do not bake"),
/// in lowercase.
const INSTRUCTION_VERBS: &[&str] = &[
    "keep", "store", "avoid", "do", "don't", "never", "please", "protect", "seal", "reseal",
];

/// A line that tells the reader what to do rather than labelling a value.
fn is_instruction(line: &str) -> bool {
    line.split_whitespace()
        .next()
        .is_some_and(|w| INSTRUCTION_VERBS.contains(&w.to_lowercase().as_str()))
}

/// A line that is one temperature, speed or drying label and nothing else
/// ("NOZZLE TEMP", "Drying temperature (°C):"); not an instruction that
/// ends in one ("Keep dry").
fn is_single_label(line: &str) -> bool {
    if is_instruction(line) {
        return false;
    }
    let mut labels = LABEL.find_iter(line);
    match (labels.next(), labels.next()) {
        (Some(m), None) => {
            !line.chars().any(|c| c.is_ascii_digit())
                && line.split_whitespace().count() <= 4
                && LABEL_TAIL.is_match(&line[m.end()..])
        }
        _ => false,
    }
}

/// Fixes common OCR misreads in numbers and joins a line that is only a
/// label to the value on the next line, since the parsers read a label's
/// value from the same line. A table (labels side by side or stacked, values
/// after them) is left as it is: which value is which can't be told, and an
/// empty field is better than a wrong one.
fn clean(text: &str) -> String {
    // Twice, as one match can hide the next ("2OO").
    let mut t = text.to_string();
    for _ in 0..2 {
        t = O_FOR_ZERO.replace_all(&t, "${1}0${2}").into_owned();
    }
    let t = DEGREE.replace_all(&t, "${1}°C${2}");
    // A falling pair ("230°C.60°C") is two values, not a range.
    let t = TEMP_PAIR.replace_all(&t, |c: &regex::Captures| {
        match (c[1].parse::<u16>(), c[2].parse::<u16>()) {
            (Ok(lo), Ok(hi)) if lo < hi => format!("{lo}-{hi}°C"),
            _ => c[0].to_string(),
        }
    });
    let t = TEMP_HOURS.replace_all(&t, "${1}°C, ${2} ${3}");
    // Colors joined by "+" are one color name, however OCR spaces them
    // ("Red+ Yellow+Blue").
    let t = PLUS.replace_all(&t, |c: &regex::Captures| {
        let parts: Vec<&str> = c[0].split('+').map(str::trim).collect();
        if parts.iter().all(|p| colors::hex_for(p).is_some()) {
            parts.join("+")
        } else {
            c[0].to_string()
        }
    });
    let lines: Vec<&str> = t.lines().map(str::trim).collect();
    let mut out = String::with_capacity(t.len());
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        let prev_is_label = i > 0 && LABEL.is_match(lines[i - 1]);
        let join = is_single_label(line)
            && !prev_is_label
            && lines.get(i + 1).is_some_and(|next| {
                next.starts_with(|c: char| c.is_ascii_digit()) && !LABEL.is_match(next)
            });
        out.push(if join { ' ' } else { '\n' });
    }
    out
}

/// "COLD WHITE" → "Cold White", "RED+BLUE" → "Red+Blue".
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            w.split('+')
                .map(title_case_word)
                .collect::<Vec<_>>()
                .join("+")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn title_case_word(w: &str) -> String {
    let mut cs = w.chars();
    match cs.next() {
        Some(f) => f
            .to_uppercase()
            .chain(cs.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// [`super::parse`] with the fixed list of brands.
    fn parse(text: &str) -> (Draft, Option<String>) {
        super::parse(text, &BrandIndex::fixed())
    }

    #[test]
    fn brands_come_from_the_index() {
        let brands = BrandIndex::new(["MarsWork", "GIANTARM"]);
        for (text, brand) in [
            ("MARSWORK Basic\nPLA", "MarsWork"),
            ("MarsWork PLA Basic Red", "MarsWork"),
            ("GIANTARM\nPLA 1.75mm Silk", "GIANTARM"),
            ("eSUN\nPLA+", "eSUN"),
        ] {
            let (d, _) = super::parse(text, &brands);
            assert_eq!(d.brand_name.as_deref(), Some(brand), "{text}");
        }
    }

    const ESUN: &str = "eSUN\nPLA+\nCOLD WHITE\n1.75mm 1KG\nNOZZLE TEMP 205-225°C\nBED TEMP 45-60°C\nLOT: B2405-17";

    #[test]
    fn reads_an_esun_label() {
        let (d, lot) = parse(ESUN);
        assert_eq!(d.brand_name.as_deref(), Some("eSUN"));
        assert_eq!(d.material_code.as_deref(), Some("PLA+"));
        assert_eq!(d.color_name.as_deref(), Some("Cold White"));
        assert_eq!(d.diameter_mm, Some(dec!(1.75)));
        assert_eq!(d.nominal_weight_g, Some(dec!(1000)));
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(205), Some(225))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(45), Some(60)));
        assert_eq!(lot.as_deref(), Some("B2405-17"));
    }

    #[test]
    fn batch_numbers_are_lot_numbers() {
        let (_, lot) = parse("PLA\nBatch No. 240517A");
        assert_eq!(lot.as_deref(), Some("240517A"));
    }

    #[test]
    fn labels_and_values_on_separate_lines() {
        let (d, lot) = parse("NOZZLE TEMP\n190-230°C\nBED TEMP:\n50-60°C\nLOT:\nB2405-17");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(50), Some(60)));
        assert_eq!(lot.as_deref(), Some("B2405-17"));
    }

    #[test]
    fn misread_degree_signs() {
        let (d, _) = parse("NOZZLE TEMP 190-230*C\nBED TEMP 50-6O C");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(50), Some(60)));
        let (d, _) = parse("PRINTING TEMP 200-220oC");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(200), Some(220))
        );
    }

    /// The OCR model has no degree sign: it reads "°C" and "℃" as "?C",
    /// "'C", "\"C" and the like.
    #[test]
    fn degree_signs_the_model_cant_read() {
        for text in [
            "Printing Temp 195?C-230?C",
            "Printing Temp 195'C-230'C",
            "Printing Temp 195\"C-230\"C",
            "Printing Temp 195’C-230”C",
            "Printing Temp 195 *c - 230 * c",
            "Printing Temp 195ºC-230ºC",
            "Printing Temp 195℃-230℃",
            "Printing Temp 195° C-230 ° C",
        ] {
            let (d, _) = parse(text);
            assert_eq!(
                (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
                (Some(195), Some(230)),
                "{text}"
            );
        }
        for text in [
            "Bed Temp:30 'C.60'C Net Weight:1KG",
            "Bed Temp:30'C -60\"C Net Weight:1KG",
        ] {
            let (d, _) = parse(text);
            assert_eq!(
                (d.bed_temp_min_c, d.bed_temp_max_c),
                (Some(30), Some(60)),
                "{text}"
            );
            assert_eq!(d.nominal_weight_g, Some(dec!(1000)), "{text}");
        }
        for text in ["Drying Conditions 55?C.8 H", "Drying Conditions 55?C8 H"] {
            let (d, _) = parse(text);
            assert_eq!(
                (d.drying_temp_c, d.drying_time_min),
                (Some(55), Some(480)),
                "{text}"
            );
        }
    }

    #[test]
    fn other_question_marks_are_not_degrees() {
        for text in ["Why 20?Can", "Q?C", "20?", "Is it 20?"] {
            assert_eq!(clean(text).trim_end(), text, "{text}");
        }
        // A falling pair isn't a range.
        assert_eq!(clean("230'C.60'C").trim_end(), "230°C.60°C");
    }

    /// The OCR reader joins a row's columns with " | ": each part is read
    /// on its own for a color, and a name never runs across it.
    #[test]
    fn columns_of_a_row_are_read_apart() {
        let (d, _) = parse("Made in China | Red");
        assert_eq!(d.color_name.as_deref(), Some("Red"));
        let (d, _) = parse("PLA | Net Weight | 1 kg\nMade in China | Red");
        assert_eq!(d.color_name.as_deref(), Some("Red"));
        assert_eq!(d.nominal_weight_g, Some(dec!(1000)));
        let (d, _) = parse("Printing Temp | 190-230°C\nBed Temp | 50-60°C");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(50), Some(60)));
        let (_, lot) = parse("LOT | B2405-17");
        assert_eq!(lot.as_deref(), Some("B2405-17"));
        let (d, _) = super::parse("Mars | Work PLA", &BrandIndex::new(["MarsWork"]));
        assert_eq!(d.brand_name, None);
    }

    /// A value that can only be one thing is read without its name: the
    /// name was misread ("Printing lemo") or printed apart from it.
    #[test]
    fn values_that_can_only_be_one_thing() {
        let (d, _) = parse("Printing lemo | 190-230?C\nPLA | Net Weight | 1 kg");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        assert_eq!(d.nominal_weight_g, Some(dec!(1000)));
        let (d, _) = parse("Drying Condltions | 55?C.8 H");
        assert_eq!((d.drying_temp_c, d.drying_time_min), (Some(55), Some(480)));
        let (d, _) = parse("55°C,8 H");
        assert_eq!((d.drying_temp_c, d.drying_time_min), (Some(55), Some(480)));
        let (d, _) = parse("Diameter | 1.75 +0.03 mm");
        assert_eq!(d.diameter_mm, Some(dec!(1.75)));
        let (d, _) = parse("1.75 ±0.02mm");
        assert_eq!(d.diameter_mm, Some(dec!(1.75)));
        // A labelled nozzle temperature wins.
        let (d, _) = parse("NOZZLE TEMP 200-220°C\n190-240°C");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(200), Some(220))
        );
        // Not a nozzle: too cool, falling, or not °C.
        for text in ["50-60°C", "230-190°C", "190-230 mm"] {
            let (d, _) = parse(text);
            assert_eq!(d.nozzle_temp_min_c, None, "{text}");
        }
        // Not drying: outside 40–90 °C or 1–48 h, or no comma.
        for text in ["120°C, 8 H", "55°C, 72 H", "65°C 8h"] {
            let (d, _) = parse(text);
            assert_eq!(d.drying_temp_c, None, "{text}");
        }
    }

    /// A filament of several colors keeps them all, however OCR spaces
    /// the "+" between them.
    #[test]
    fn several_colors_joined_by_plus() {
        for text in [
            "PLA 1.75mm Silk Red+ Yellow+Blue",
            "PLA 1.75mm | Silk Red + Yellow + Blue",
            "Silk Red+Yellow+Blue",
        ] {
            let (d, _) = parse(text);
            assert_eq!(d.color_name.as_deref(), Some("Red+Yellow+Blue"), "{text}");
        }
        // A "+" after a material isn't between colors.
        let (d, _) = parse("eSUN PLA+ Black 1.75mm 1kg");
        assert_eq!(d.color_name.as_deref(), Some("Black"));
        assert_eq!(d.material_code.as_deref(), Some("PLA+"));
    }

    /// The kind of a material may be on the line next to it ("Silk Lime
    /// Green" over "PLA Filament").
    #[test]
    fn a_material_kind_on_the_next_line() {
        let (d, _) = parse("Silk Lime Green\nPLA Filament");
        assert_eq!(d.material_code.as_deref(), Some("PLA-SILK"));
        assert_eq!(d.color_name.as_deref(), Some("Lime Green"));
        let (d, _) = parse("PLA\nMatte Black");
        assert_eq!(d.material_code.as_deref(), Some("PLA-MATTE"));
        // Only a kind of the material found, never another material.
        let (d, _) = parse("PETG Filament\nSilk Gold");
        assert_eq!(d.material_code.as_deref(), Some("PETG"));
    }

    /// The clean-up never joins across a line break: a "+" or a number
    /// at the end of one line and a color or "'C" at the start of the next
    /// are apart.
    #[test]
    fn the_clean_up_stays_within_a_line() {
        for text in [
            "Size 230\n'C is next",
            "30°C\n.60°C",
            "White+\nBlack",
            "55°C\n8 H",
            "200-\n230°C",
            "55°C,\n8 H",
        ] {
            assert_eq!(clean(text).trim_end(), text, "{text}");
        }
        let (d, _) = parse("PLA+\nRED+\nBlue");
        assert_ne!(d.color_name.as_deref(), Some("Red+Blue"));
    }

    /// A labelled temperature that can't be that field's (a value read
    /// on the wrong row) is dropped rather than saved.
    #[test]
    fn temperatures_that_cant_be_their_field_are_dropped() {
        let (d, _) = parse("Bed Temp | 190-230°C");
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (None, None));
        // A range only a nozzle takes is still read as one.
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        let (d, _) = parse("Printing Temp | 50-60°C");
        assert_eq!((d.nozzle_temp_min_c, d.nozzle_temp_max_c), (None, None));
        let (d, _) = parse("Nozzle Temp 200-220°C\nBed Temp 55-65°C");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(200), Some(220))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(55), Some(65)));
    }

    /// Beds for PEEK, PEKK and ULTEM run to 160 °C.
    #[test]
    fn hot_beds_are_kept() {
        let (d, _) = parse("PEEK\nNozzle Temp 380-420°C\nBed Temp 140-160°C");
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(140), Some(160)));
    }

    /// A lot number is on its label's line, or on the next when the label
    /// is alone on its own; "a lot" at a line's end takes nothing.
    #[test]
    fn lot_numbers_stay_with_their_label() {
        assert_eq!(parse("Made with a lot\n12345 units").1, None);
        assert_eq!(parse("Sold by the lot\nB2405-17").1, None);
        assert_eq!(parse("LOT:\nB2405-17").1.as_deref(), Some("B2405-17"));
        assert_eq!(parse("Batch No.\n240517A").1.as_deref(), Some("240517A"));
        assert_eq!(parse("LOT: B2405-17").1.as_deref(), Some("B2405-17"));
    }

    #[test]
    fn missing_temperatures_stay_empty() {
        let (d, _) = parse("SUNLU\nPETG\nBLACK\n1.75mm 1kg");
        assert_eq!(d.brand_name.as_deref(), Some("SUNLU"));
        assert_eq!(d.material_code.as_deref(), Some("PETG"));
        assert_eq!(d.color_name.as_deref(), Some("Black"));
        assert_eq!(d.nozzle_temp_min_c, None);
        assert_eq!(d.nozzle_temp_max_c, None);
        assert_eq!(d.bed_temp_min_c, None);
        assert_eq!(d.bed_temp_max_c, None);
    }

    #[test]
    fn junk_gives_nothing() {
        let (d, lot) = parse("|||\n1 2");
        assert_eq!(d, Draft::default());
        assert_eq!(lot, None);
    }

    #[test]
    fn table_layouts_are_not_joined() {
        for text in [
            "NOZZLE TEMP BED TEMP\n190-230°C 50-60°C",
            "NOZZLE TEMP\nBED TEMP\n190-230°C\n50-60°C",
        ] {
            let (d, _) = parse(text);
            // Which bed value is which can't be told; a range only a nozzle
            // takes is read as one without its label.
            assert_eq!(
                (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
                (Some(190), Some(230)),
                "{text}"
            );
            assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (None, None), "{text}");
        }
    }

    #[test]
    fn prose_is_not_a_label() {
        // "dry" in a sentence isn't a drying label to join to the next line.
        assert!(!is_single_label("Keep in a dry place"));
        assert!(is_single_label("Drying temperature:"));
        assert!(!is_single_label("NOZZLE TEMP BED TEMP"));
        let (d, _) = parse("Keep in a dry place\n65°C 8h");
        assert_eq!((d.drying_temp_c, d.drying_time_min), (None, None));
    }

    #[test]
    fn colors_come_from_short_lines_not_prose() {
        let (d, _) = parse("PLA\nClear the nozzle before use\nCOLD WHITE");
        assert_eq!(d.color_name.as_deref(), Some("Cold White"));
        let (d, _) = parse("PLA\nClear the nozzle\nCOLD WHITE");
        assert_eq!(d.color_name.as_deref(), Some("Cold White"));
    }

    #[test]
    fn colors_on_long_spec_lines() {
        for (text, color) in [
            ("eSUN\nPLA+ 1.75mm 1KG COLD WHITE FILAMENT", "Cold White"),
            ("eSUN PLA+ Black 1.75mm 1kg Spool Refill", "Black"),
            ("SUNLU PETG 1.75MM 1KG TRANSPARENT RED", "Transparent Red"),
        ] {
            assert_eq!(parse(text).0.color_name.as_deref(), Some(color), "{text}");
        }
        // A short color line still wins over a long one.
        let (d, _) = parse("PLA+ 1.75mm 1KG RED FILAMENT SPOOL\nCOLD WHITE");
        assert_eq!(d.color_name.as_deref(), Some("Cold White"));
        // Known limit: a sentence in capitals with specs on it reads as a
        // spec line, so the color it mentions is taken, with the word
        // before it. Telling it from a title in capitals ("PLA FOR 3D
        // PRINTERS WHITE 1KG") would need grammar; the form marks the
        // color to check.
        let (d, _) = parse("ESUN PLA+ COMES IN A WHITE BOX");
        assert_eq!(d.color_name.as_deref(), Some("A White"));
    }

    #[test]
    fn no_colors_from_long_lines_that_arent_specs() {
        for text in [
            // No material, size or brand: shouting, not a spec.
            "KEEP AWAY FROM WHITE HOT SURFACES NOW",
            // Prose.
            "Store PLA in a cool place away from white light",
            "Keep the 1kg PLA spool sealed when not in use. White residue is normal.",
            // An instruction, even in capitals.
            "AVOID BLACK PLA 1KG SPOOLS NEAR HEAT",
        ] {
            assert_eq!(parse(text).0.color_name, None, "{text}");
        }
    }

    #[test]
    fn short_instructions_give_no_color() {
        for text in ["KEEP FROM WHITE HEAT", "Avoid Black Mould"] {
            assert_eq!(parse(text).0.color_name, None, "{text}");
        }
    }

    #[test]
    fn instructions_are_not_joined_to_the_next_line() {
        for first in [
            "Keep dry",
            "KEEP DRY",
            "Store dry",
            "Do not bake",
            "Avoid drying",
        ] {
            assert!(!is_single_label(first), "{first}");
            let (d, _) = parse(&format!("{first}\n65°C 8h"));
            assert_eq!(
                (d.drying_temp_c, d.drying_time_min),
                (None, None),
                "{first}"
            );
        }
        // A real label still is.
        let (d, _) = parse("DRYING\n65°C 8h");
        assert_eq!((d.drying_temp_c, d.drying_time_min), (Some(65), Some(480)));
    }

    #[test]
    fn sizes_are_not_lot_numbers() {
        assert_eq!(parse("BATCH 1KG").1, None);
        assert_eq!(parse("LOT\n1.75MM 1KG").1, None);
        assert_eq!(
            parse("LOT 500G\nLOT: B2405-17").1.as_deref(),
            Some("B2405-17")
        );
    }

    #[test]
    fn words_after_lot_are_not_lot_numbers() {
        let (_, lot) = parse("Made with a lot more care");
        assert_eq!(lot, None);
    }

    /// What the built-in reader gives for real labels (the photos in
    /// tests/fixtures, and the photos they were cropped from), as each
    /// recorded it: by rows, and (the box) by columns as it read before.
    mod recorded {
        pub const GIANTARM: &str = "CLA\nAUW\nGIANTARM\nPLA 1.75mm Silk Red+ Yellow+Blue\n700-001-1587 BTBG048BJ\nPrinting Temp 195?C-230?C | :\nBed Temp:30 'C.60'C Net Weight:1KG\nMADE IN CHINA";
        pub const GIANTARM_WHOLE: &str = "NAN\nGIANTARM\nPLA 1.75mm Silk Red+ Yellow+Blue\n700-001-1587 BTBG048BJ\nPrinting Temp: 195?C-230?C\nBed Temp:30'C -60\"C Net Weight:1KG\nMADE IN CHINA\nP\n3";
        pub const MARSWORK_STICKER: &str =
            "A 3\nN\nT\nJ\n850069227661\nMarsWork PLA Basic Red\nNEW | MADE IN CHINA";
        pub const MARSWORK_STICKER_WHOLE: &str =
            "OK\n1\nS\nA\nOMTM\n850069227661\nMarsWork PLA Basic Red\nNEW | MADE IN CHINA";
        pub const MARSWORK_BOX: &str = "S\nDiameter | 1.75 +0.03 mm\nPrinting lemo | 190-230?C\nPLA | Net Weight | ko\nMARSWORK Basic\nFilament Code | 10303\nDrying Conditions | 55?C.8 H\nMade in China | Red";
        pub const MARSWORK_BOX_WHOLE: &str = "n | G\nA | F\nS\nA\nS\nC\nDN | OT\nDiameter | 1.75 +0.03 mm\nPrinting Temp | 190-230?C\nPLA | Net Weight | 1 kg\nMARSWORK Basic | Filament Code | 10303\nDrying Conditions | 55?C8 H\nMade in China | Red";
        /// The box read a column at a time, before rows were rebuilt.
        pub const MARSWORK_BOX_COLUMNS: &str = "S\nDiameter\nPrinting lemo\nNet Weight\nFilament Code\nDrying Conditions\n1.75 +0.03 mm\n190-230?C\nko\n10303\n55?C.8 H\nMade in China Red\nPLA\nMARSWORK Basic";
        pub const MARSWORK_BOX_WHOLE_COLUMNS: &str = "G\nn\nA\nF\nS\nA\nS\nC\nDN OT\n1.75 +0.03 mm\n190-230?C\n1 kg\n10303\n55?C8 H\nMade in China\nDiameter\nPrinting Temp\nNet Weight\nFilament Code\nDrying Conditions\nPLA\nMARSWORK Basic\nRed";
        pub const MIKA3D: &str = "0\nC\nOMiKA3D | T | D\nSilk Lime Green\nPLA Filament\nA\nT\nDiameter: 1.75mm\nNet Weight: 1KG/Spool\nSuggest Print Temp: 200-235?C\nE\nL | CAY";
        pub const MIKA3D_WHOLE: &str = "SOMiKA31 | U | L | 3\n#n\nSilk Lime Green\nPLA Filament\nDiameter: 1.75mm\nNet Weight: 1KG/Spool\nSuggest Print Temp: 200-235?C";
        /// The same photo as the reader rebuilds its rows now.
        pub const MIKA3D_WHOLE_ROWS: &str = "SOMiKA31 | U\nL | 3\n#n\nSilk Lime Green\nPLA Filament\nDiameter: 1.75mm\nNet Weight: 1KG/Spool\nSuggest Print Temp: 200-235?C";
    }

    /// The catalog's spelling of the brands on the recorded labels.
    fn label_brands() -> BrandIndex {
        BrandIndex::new(["GIANTARM", "MarsWork", "MIKA3D", "Prusament", "Polymaker"])
    }

    type Temps = (Option<i16>, Option<i16>);

    /// What a recorded label should give; `None` where it isn't readable.
    struct Want {
        brand: Option<&'static str>,
        material: &'static str,
        color: Option<&'static str>,
        diameter: Option<rust_decimal::Decimal>,
        weight: Option<rust_decimal::Decimal>,
        nozzle: Temps,
        bed: Temps,
        drying: (Option<i16>, Option<i32>),
    }

    fn check(name: &str, text: &str, want: &Want) {
        let (d, _) = super::parse(text, &label_brands());
        assert_eq!(d.brand_name.as_deref(), want.brand, "{name}: brand");
        assert_eq!(
            d.material_code.as_deref(),
            Some(want.material),
            "{name}: material"
        );
        assert_eq!(d.color_name.as_deref(), want.color, "{name}: color");
        assert_eq!(d.diameter_mm, want.diameter, "{name}: diameter");
        assert_eq!(d.nominal_weight_g, want.weight, "{name}: weight");
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            want.nozzle,
            "{name}: nozzle"
        );
        assert_eq!(
            (d.bed_temp_min_c, d.bed_temp_max_c),
            want.bed,
            "{name}: bed"
        );
        assert_eq!(
            (d.drying_temp_c, d.drying_time_min),
            want.drying,
            "{name}: drying"
        );
    }

    const GIANTARM_WANT: Want = Want {
        brand: Some("GIANTARM"),
        material: "PLA-SILK",
        color: Some("Red+Yellow+Blue"),
        diameter: Some(dec!(1.75)),
        weight: Some(dec!(1000)),
        nozzle: (Some(195), Some(230)),
        bed: (Some(30), Some(60)),
        drying: (None, None),
    };
    const MARSWORK_STICKER_WANT: Want = Want {
        brand: Some("MarsWork"),
        material: "PLA",
        color: Some("Red"),
        diameter: None,
        weight: None,
        nozzle: (None, None),
        bed: (None, None),
        drying: (None, None),
    };
    const MARSWORK_BOX_WANT: Want = Want {
        brand: Some("MarsWork"),
        material: "PLA",
        color: Some("Red"),
        diameter: Some(dec!(1.75)),
        weight: Some(dec!(1000)),
        nozzle: (Some(190), Some(230)),
        bed: (None, None),
        drying: (Some(55), Some(480)),
    };
    const MIKA3D_WANT: Want = Want {
        brand: Some("MIKA3D"),
        material: "PLA-SILK",
        color: Some("Lime Green"),
        diameter: Some(dec!(1.75)),
        weight: Some(dec!(1000)),
        nozzle: (Some(200), Some(235)),
        bed: (None, None),
        drying: (None, None),
    };

    #[test]
    fn reads_the_recorded_giantarm_label() {
        check("crop", recorded::GIANTARM, &GIANTARM_WANT);
        check("whole", recorded::GIANTARM_WHOLE, &GIANTARM_WANT);
    }

    #[test]
    fn reads_the_recorded_marswork_sticker() {
        check("crop", recorded::MARSWORK_STICKER, &MARSWORK_STICKER_WANT);
        check(
            "whole",
            recorded::MARSWORK_STICKER_WHOLE,
            &MARSWORK_STICKER_WANT,
        );
    }

    #[test]
    fn reads_the_recorded_marswork_box() {
        check("whole", recorded::MARSWORK_BOX_WHOLE, &MARSWORK_BOX_WANT);
        // The crop's "1 kg" reads as "ko".
        let crop = Want {
            weight: None,
            ..MARSWORK_BOX_WANT
        };
        check("crop", recorded::MARSWORK_BOX, &crop);
        // Read by columns, the values that can only be one thing are still
        // read; the crop's "Made in China Red" is one line of prose.
        check(
            "crop by columns",
            recorded::MARSWORK_BOX_COLUMNS,
            &Want {
                color: None,
                ..crop
            },
        );
        check(
            "whole by columns",
            recorded::MARSWORK_BOX_WHOLE_COLUMNS,
            &MARSWORK_BOX_WANT,
        );
    }

    #[test]
    fn reads_the_recorded_mika3d_label() {
        check("crop", recorded::MIKA3D, &MIKA3D_WANT);
        // The whole photo's logo reads "SOMiKA31": the cube before the
        // name read as "SO", the D as a 1.
        check("whole", recorded::MIKA3D_WHOLE, &MIKA3D_WANT);
        check("whole by rows", recorded::MIKA3D_WHOLE_ROWS, &MIKA3D_WANT);
    }

    /// `image` turned `degrees` clockwise on a white page big enough for
    /// all of it, as a JPEG: a label photographed a little off level.
    fn turned(image: &image::RgbImage, degrees: f32) -> Vec<u8> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (w, h) = (image.width() as f32, image.height() as f32);
        let (nw, nh) = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
        let out = image::RgbImage::from_fn(nw.ceil() as u32, nh.ceil() as u32, |x, y| {
            // Where this pixel was before turning, about the centres.
            let (dx, dy) = (x as f32 - nw / 2.0, y as f32 - nh / 2.0);
            let (sx, sy) = (
                dx * cos + dy * sin + w / 2.0,
                -dx * sin + dy * cos + h / 2.0,
            );
            if sx >= 0.0 && sy >= 0.0 && sx < w && sy < h {
                *image.get_pixel(sx as u32, sy as u32)
            } else {
                image::Rgb([255, 255, 255])
            }
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode_image(&out)
            .unwrap();
        jpeg
    }

    /// The photos in tests/fixtures read by the real models, then parsed,
    /// with the models loaded once for all of them (loading takes most of
    /// a debug build's time): only when `OCR_TEST_MODELS` names a folder
    /// with them, as CI sets it. The box is also read turned 3° each way.
    #[tokio::test]
    async fn reads_the_photos_with_the_real_models() {
        let Ok(from) = std::env::var("OCR_TEST_MODELS") else {
            eprintln!("reads_the_photos_with_the_real_models: skipped, OCR_TEST_MODELS isn't set");
            return;
        };
        let dir = std::env::temp_dir().join(format!("rc-label-photos-{}", std::process::id()));
        let models = super::super::ocr::OcrModels::new(
            crate::config::OcrConfig {
                models_url: from,
                models_dir: dir.clone(),
            },
            reqwest::Client::new(),
        );
        let read = |bytes: Vec<u8>| {
            let photo = super::super::label::Checked {
                media_type: "image/jpeg",
                bytes: std::sync::Arc::new(bytes),
            };
            let models = &models;
            async move { models.read_text(&[photo]).await.unwrap() }
        };
        let fixture = |file: &str| {
            std::fs::read(format!(
                "{}/tests/fixtures/{file}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap()
        };
        // The box's "1 kg" reads as "ko".
        let box_want = Want {
            weight: None,
            ..MARSWORK_BOX_WANT
        };
        for (file, want) in [
            ("label-giantarm-silk.jpg", &GIANTARM_WANT),
            ("label-marswork-sticker.jpg", &MARSWORK_STICKER_WANT),
            ("label-marswork-box.jpg", &box_want),
            ("label-mika3d-silk.jpg", &MIKA3D_WANT),
        ] {
            let text = read(fixture(file)).await;
            eprintln!("{file}: {text:?}");
            check(file, &text, want);
        }
        let upright = image::load_from_memory(&fixture("label-marswork-box.jpg"))
            .unwrap()
            .to_rgb8();
        for degrees in [3.0, -3.0] {
            let text = read(turned(&upright, degrees)).await;
            eprintln!("box turned {degrees}°: {text:?}");
            // Each value still on its name's row, and read as its own; the
            // logo is less legible turned, so its brand isn't asserted.
            for row in ["Diameter | 1.75", "| 190-230?C", "Drying Conditions | 55?C"] {
                assert!(text.contains(row), "{degrees}°: {row} not in {text:?}");
            }
            let (d, _) = super::parse(&text, &label_brands());
            assert_eq!(d.diameter_mm, box_want.diameter, "{degrees}°");
            assert_eq!(
                (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
                box_want.nozzle,
                "{degrees}°"
            );
            assert_eq!(
                (d.bed_temp_min_c, d.bed_temp_max_c),
                (None, None),
                "{degrees}°"
            );
            assert_eq!(
                (d.drying_temp_c, d.drying_time_min),
                box_want.drying,
                "{degrees}°"
            );
            assert_eq!(d.color_name.as_deref(), box_want.color, "{degrees}°");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
