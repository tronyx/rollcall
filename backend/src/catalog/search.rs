//! Searching the loaded sources: the corrected view of them, the merging of a
//! color that is in two, and how well a result matches the words.

use super::{Entry, Fields, Loaded, Size, Source, corrections::apply, same_line, sort_sizes};
use std::{collections::HashMap, sync::Arc};

/// The loaded sources with renames applied, kept until one of them is
/// loaded again.
pub(super) struct View {
    /// What it was made from.
    pub(super) from: Vec<Arc<Loaded>>,
    /// Each source's entries, renamed where a correction says.
    pub(super) entries: Vec<Arc<Vec<Entry>>>,
    /// The other corrections, by the id of the record they fix.
    pub(super) specs: HashMap<String, Fields>,
    /// The records in `specs`, with their source and product line, by each
    /// key of theirs: how a hit finds the correction to its color's record
    /// in another source, one its words didn't match. A key two records of
    /// one source share (the same color name in two product lines) isn't
    /// listed: it doesn't say which color it is.
    pub(super) spec_keys: HashMap<String, Vec<(Source, String, String)>>,
    /// Where each box barcode is: the source, the entry and each size.
    pub(super) barcodes: HashMap<String, Vec<(usize, usize, usize)>>,
}

impl View {
    pub(super) fn new(from: Vec<Arc<Loaded>>) -> Self {
        let mut identity: HashMap<String, Fields> = HashMap::new();
        let mut specs: HashMap<String, Fields> = HashMap::new();
        for c in &from {
            for (id, f) in &c.corrections.identity {
                identity
                    .entry(id.clone())
                    .or_default()
                    .extend(f.iter().cloned());
            }
            for (id, f) in &c.corrections.specs {
                specs
                    .entry(id.clone())
                    .or_default()
                    .extend(f.iter().cloned());
            }
        }
        let entries: Vec<Arc<Vec<Entry>>> = from
            .iter()
            .map(|c| {
                if !c.entries.iter().any(|e| identity.contains_key(&e.id)) {
                    return c.entries.clone();
                }
                let mut list = (*c.entries).clone();
                for e in &mut list {
                    if let Some(f) = identity.get(&e.id) {
                        apply(e, f);
                    }
                }
                Arc::new(list)
            })
            .collect();
        let mut spec_keys: HashMap<String, Vec<(Source, String, String)>> = HashMap::new();
        if !specs.is_empty() {
            let all = || entries.iter().flat_map(|l| l.iter());
            for e in all().filter(|e| specs.contains_key(&e.id)) {
                for k in &e.keys {
                    spec_keys.entry(k.clone()).or_default().push((
                        e.source,
                        e.id.clone(),
                        e.line.clone(),
                    ));
                }
            }
            // How many records of each source carry each of those keys.
            let mut carried: HashMap<(&str, Source), usize> = HashMap::new();
            for e in all() {
                for k in e.keys.iter().filter(|k| spec_keys.contains_key(*k)) {
                    *carried.entry((k.as_str(), e.source)).or_default() += 1;
                }
            }
            let ambiguous: Vec<String> = carried
                .into_iter()
                .filter(|(_, n)| *n > 1)
                .map(|((k, _), _)| k.to_string())
                .collect();
            for k in ambiguous {
                spec_keys.remove(&k);
            }
        }
        let mut barcodes: HashMap<String, Vec<(usize, usize, usize)>> = HashMap::new();
        for (i, list) in entries.iter().enumerate() {
            for (j, e) in list.iter().enumerate() {
                for (k, size) in e.sizes.iter().enumerate() {
                    for code in size.barcodes.iter().chain(&size.shared_barcodes) {
                        // Each size with it: one filament can carry a code on two.
                        barcodes.entry(code.clone()).or_default().push((i, j, k));
                    }
                }
            }
        }
        Self {
            from,
            entries,
            specs,
            spec_keys,
            barcodes,
        }
    }

    /// The entries carrying a box barcode, each with the size that does,
    /// as a search shows them: filled in from the same color's records in
    /// the other sources, and corrected.
    pub(super) fn by_barcode(&self, code: &str) -> Vec<(Entry, Size)> {
        let Some(at) = self.barcodes.get(code) else {
            return Vec::new();
        };
        let mut found: Vec<(Entry, Size)> = Vec::new();
        for &(i, j, k) in at {
            let Some(own) = self.entries.get(i).and_then(|l| l.get(j)) else {
                continue;
            };
            let Some(s) = own.sizes.get(k) else {
                continue;
            };
            let (w, d) = (s.weight_g, s.diameter_mm);
            // Its records in every source, in the order a search joins them:
            // once one with a product line has joined, only that line can.
            let mut line = own.line.as_str();
            let mut records: Vec<&Entry> = Vec::new();
            for r in self.entries.iter().flat_map(|l| l.iter()) {
                let joins = std::ptr::eq(r, own)
                    || (r.keys.iter().any(|k| own.keys.contains(k)) && same_line(line, &r.line));
                if joins {
                    if line.is_empty() {
                        line = &r.line;
                    }
                    records.push(r);
                }
            }
            let mut e = records[0].clone();
            for r in &records[1..] {
                fill_in(&mut e, r);
            }
            self.correct(&mut e, &records, line);
            let Some(size) = e
                .sizes
                .iter()
                .find(|s| s.weight_g == w && s.diameter_mm == d)
                .cloned()
            else {
                continue;
            };
            // Two sources' records of one color with the code are one match.
            if !found.iter().any(|(f, s)| {
                f.id == e.id && (s.weight_g, s.diameter_mm) == (size.weight_g, size.diameter_mm)
            }) {
                found.push((e, size));
            }
        }
        found
    }

    /// Applies the corrections to a hit's records: the same color's record
    /// in another source, one the hit didn't join, is found by its keys.
    /// Corrections win over every source; the shown record's own last.
    pub(super) fn correct(&self, e: &mut Entry, records: &[&Entry], line: &str) {
        if self.specs.is_empty() {
            return;
        }
        let mut ids: Vec<&str> = Vec::new();
        for r in records {
            // Only the same color's record in another source, and not
            // another product line's.
            let by_key = r
                .keys
                .iter()
                .filter_map(|k| self.spec_keys.get(k))
                .flatten()
                .filter(|(source, _, l)| *source != r.source && same_line(line, l))
                .map(|(_, id, _)| id);
            for id in std::iter::once(&r.id).chain(by_key) {
                if !ids.contains(&id.as_str()) {
                    ids.push(id);
                }
            }
        }
        for id in ids.iter().rev() {
            if let Some(f) = self.specs.get(*id) {
                apply(e, f);
            }
        }
    }

    pub(super) fn is_of(&self, loaded: &[Arc<Loaded>]) -> bool {
        self.from.len() == loaded.len()
            && self.from.iter().zip(loaded).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

/// Fills what `e` lacks from the same color in a later source: missing
/// values, and sizes it doesn't list (marked as `other`'s).
pub(super) fn fill_in(e: &mut Entry, other: &Entry) {
    macro_rules! gap {
        ($($f:ident),*) => {$(
            if e.$f.is_none() {
                e.$f = other.$f.clone();
            }
        )*};
    }
    // The source that knows more colors has them all.
    if other.color_hexes.len() > e.color_hexes.len() {
        e.color_hexes = other.color_hexes.clone();
        e.color_hex = e.color_hexes.first().cloned();
    }
    if e.color_hexes.len() < 2 {
        e.multi_color = None;
    } else if e.multi_color.is_none() {
        e.multi_color = other.multi_color;
    }
    gap!(
        color_hex,
        finish,
        nozzle_temp_min_c,
        nozzle_temp_max_c,
        bed_temp_min_c,
        bed_temp_max_c,
        print_speed_min_mm_s,
        print_speed_max_mm_s,
        drying_temp_c,
        drying_time_min,
        density_g_cm3,
        td_value
    );
    for s in &other.sizes {
        match e
            .sizes
            .iter_mut()
            .find(|t| t.weight_g == s.weight_g && t.diameter_mm == s.diameter_mm)
        {
            Some(t) => {
                if t.tare_g.is_none() {
                    t.tare_g = s.tare_g;
                }
                for code in &s.barcodes {
                    if !t.barcodes.contains(code) {
                        t.barcodes.push(code.clone());
                    }
                }
            }
            None => e.sizes.push(Size {
                from_id: s.from_id.clone().or_else(|| Some(other.id.clone())),
                ..s.clone()
            }),
        }
    }
    sort_sizes(&mut e.sizes);
}

/// Whole words that match rank first, and colors still made before discontinued ones.
pub(super) fn score(e: &Entry, words: &[String]) -> i32 {
    let mut s = 0;
    for w in words {
        for field in [
            &e.color_name,
            &e.brand_name,
            &e.material_code,
            &e.product_name,
        ] {
            let f = field.to_lowercase();
            if f == *w {
                s += 3;
            } else if f.split(|c: char| !c.is_alphanumeric()).any(|p| p == w) {
                s += 2;
            }
        }
    }
    if e.discontinued {
        s -= 100;
    }
    s
}
