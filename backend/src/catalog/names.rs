//! How names are cleaned and compared: the keys that match one color in two
//! sources, product lines and the material and product names.

use super::materials;

/// The words of a name with "Plus" as "+" and a "+" joined to the word
/// before it: "PLA Plus" and "PLA +" are both "PLA+".
fn plus_words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| {
            if w.eq_ignore_ascii_case("plus") {
                "+"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" +", "+")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Only the letters, digits and "+", lowercase: PLA and PLA+ are two
/// materials.
fn squash(s: &str) -> String {
    plus_words(s)
        .join(" ")
        .chars()
        .filter(|c| *c == '+' || c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The material as keys see it: a product named "Standard PLA+" or "PLA
/// Plus" is a PLA+ even when its material is PLA, as the Open Filament
/// Database often has it. For SpoolmanDB the product is the material as
/// written, so its "ABS+" (code ABS) stays an ABS+.
pub(super) fn key_material(material: &str, product: &str) -> String {
    let m = squash(material);
    if m.is_empty() || m.ends_with('+') {
        return material.to_string();
    }
    let plus = format!("{m}+");
    if plus_words(product).iter().any(|w| squash(w) == plus) {
        format!("{material}+")
    } else {
        material.to_string()
    }
}

/// A SpoolmanDB color's keys. Its product is the material as written, so
/// its "ABS+" (code ABS) stays an ABS+. A "Plus" in front of the color may
/// belong to the material, so such a color has a second key with it there:
/// AzureFilm's ABS "Plus BLACK" is the Black of its ABS Plus, an ABS+, while
/// TECBEARS' PLA "Plus High Speed Grey" is the Open Filament Database's
/// "Plus High Speed PLA" in Grey.
pub(super) fn spoolmandb_keys(
    brand: &str,
    material: &str,
    written: &str,
    name: &str,
) -> Vec<String> {
    let key = key_material(material, written);
    let mut keys = vec![match_key(brand, &key, name)];
    let words = plus_words(name);
    if let Some((first, rest)) = words.split_first()
        && first == "+"
        && !rest.is_empty()
    {
        let key = if squash(&key).ends_with('+') {
            key
        } else {
            format!("{key}+")
        };
        keys.push(match_key(brand, &key, &rest.join(" ")));
    }
    keys
}

/// Brand, material and color with only letters and digits, lowercase: the
/// same color in two sources has the same key.
pub(super) fn match_key(brand: &str, material: &str, color: &str) -> String {
    [brand, material, color].map(squash).join("|")
}

/// A product line as names compare: without the brand's words and the
/// material word, squashed like a key ("Sunlu PLA Matte" and "PLA Matte"
/// are both "matte"). Only the material, or no product name, is no line.
/// The same rule as the frontend's `findMatch` and the Rollcall Filament
/// Database's duplicate check.
pub(super) fn product_line(product: &str, brand: &str, material: &str) -> String {
    let key = key_material(material, product);
    let drop: Vec<String> = brand
        .split_whitespace()
        .chain([material, key.as_str()])
        .map(squash)
        .collect();
    plus_words(product)
        .iter()
        .map(|w| squash(w))
        .filter(|w| !w.is_empty() && !drop.contains(w))
        .collect()
}

/// Two product lines are of one filament when they're the same or either
/// is none: "PLA Matte" and "PLA Silk" in Black are two filaments.
pub(super) fn same_line(a: &str, b: &str) -> bool {
    a.is_empty() || b.is_empty() || a == b
}

/// An Open Filament Database color's keys: by its name, and by its product
/// line and name without the material ("PolyLite PETG", "Blue" is also
/// "PolyLite Blue").
pub(super) fn ofd_keys(brand: &str, material: &str, product: &str, color: &str) -> Vec<String> {
    let key = key_material(material, product);
    let mut keys = vec![match_key(brand, &key, color)];
    let line: Vec<String> = plus_words(product)
        .into_iter()
        .filter(|w| !w.eq_ignore_ascii_case(material) && !w.eq_ignore_ascii_case(&key))
        .collect();
    if !line.is_empty() {
        keys.push(match_key(
            brand,
            &key,
            &format!("{} {color}", line.join(" ")),
        ));
    }
    keys
}

/// SpoolmanDB's material names as Rollcall's codes: "Flexible (TPU)" is TPU,
/// "Polycarbonate (PC)" is PC, "PLA+" stays PLA+, and one Rollcall doesn't
/// ship, like "PEKK", is its own code, added to the list when it's used.
pub(super) fn material_code(name: &str) -> String {
    let name = name.trim();
    let inner = name
        .rfind('(')
        .zip(name.rfind(')'))
        .filter(|(a, b)| a < b)
        .map(|(a, b)| name[a + 1..b].trim())
        .filter(|s| !s.is_empty());
    let name = inner.unwrap_or(name);
    materials::from_text(name).unwrap_or_else(|| name.to_uppercase())
}

/// The filament's name without the brand in front: "Prusament PLA Blend"
/// from Prusament is "PLA Blend".
pub(super) fn product_name(brand: &str, name: &str) -> String {
    let name = name.trim();
    let rest = name
        .get(..brand.len())
        .filter(|p| p.eq_ignore_ascii_case(brand))
        .map(|_| {
            name[brand.len()..]
                .trim_start_matches([' ', '-', '_'])
                .trim()
        });
    match rest {
        Some(r) if !r.is_empty() => r.to_string(),
        _ => name.to_string(),
    }
}
