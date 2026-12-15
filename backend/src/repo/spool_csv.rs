//! Your spools as a CSV file, for spreadsheets, and adding spools from one.

use super::{lookups, spools};
use crate::{
    db::Db,
    error::{AppError, AppResult},
    materials,
    models::{
        Access, AcquisitionKind, CreateSpool, Finish, MAX_COLORS, MAX_SPOOL_COUNT, MultiColor,
        NewFilament, SpoolFilter, SpoolStatus, normalize_hex,
    },
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{
    collections::{HashMap, hash_map::Entry},
    str::FromStr,
};
use uuid::Uuid;

/// The columns, in order. An import needs `brand`, `material`, `color` and
/// `initial_weight_g`; the rest may be left out or empty.
pub const COLUMNS: &[&str] = &[
    "label_code",
    "brand",
    "material",
    "product",
    "color",
    "color_hex",
    "diameter_mm",
    "status",
    "location",
    "spool_count",
    "initial_weight_g",
    "remaining_weight_g",
    "tare_weight_g",
    "refill",
    "purchase_price",
    "currency",
    "purchase_date",
    "vendor",
    "acquisition",
    "discounted",
    "discount_note",
    "lot_number",
    "notes",
    "finish",
    "color_hexes",
    "multi_color",
];

const REQUIRED: &[&str] = &["brand", "material", "color", "initial_weight_g"];

/// The most rows one import takes.
pub const MAX_ROWS: usize = 5000;

/// Whether a spreadsheet would run a cell as a formula: text that starts
/// with `=`, `+`, `-` or `@`, or with a tab or carriage return before one.
/// Apostrophes in front don't count, so text that is already guarded is
/// guarded once more and comes back as it was.
fn reads_as_formula(cell: &str) -> bool {
    cell.trim_start_matches('\'')
        .starts_with(['=', '+', '-', '@', '\t', '\r'])
}

/// A text cell for a CSV export. Brand names, notes and the like can come
/// from a product page or another account, and a spreadsheet runs a cell
/// starting with `=`, `+`, `-` or `@` as a formula. Those get a `'` in
/// front, which spreadsheets show as plain text. Numbers Rollcall writes
/// itself don't go through here.
pub(crate) fn guard(cell: &str) -> String {
    if reads_as_formula(cell) {
        format!("'{cell}")
    } else {
        cell.to_string()
    }
}

/// A text cell from an import, without the `'` that [`guard`] put there.
fn unguard(cell: &str) -> &str {
    match cell.strip_prefix('\'') {
        Some(rest) if reads_as_formula(rest) => rest,
        _ => cell,
    }
}

/// Your own spools (not ones shared with you), all statuses, as CSV.
pub async fn export(pool: &Db, me: Uuid) -> AppResult<String> {
    let filter = SpoolFilter {
        include_empty: true,
        ..Default::default()
    };
    let list = spools::list_spools(pool, me, &filter).await?;
    let mut w = csv::Writer::from_writer(Vec::new());
    let csv_err = |e: csv::Error| AppError::Internal(e.into());
    w.write_record(COLUMNS).map_err(csv_err)?;
    // Text goes through `guard`; numbers, dates and Rollcall's own words
    // (statuses, true/false) are written as they are.
    let opt = |v: &Option<String>| v.as_deref().map(guard).unwrap_or_default();
    let dec = |v: Option<Decimal>| v.map(|d| d.normalize().to_string()).unwrap_or_default();
    for s in list.iter().filter(|s| s.access == Access::Owner.as_str()) {
        w.write_record([
            opt(&s.label_code),
            guard(&s.brand_name),
            guard(&s.material_code),
            opt(&s.product_name),
            guard(&s.color_name),
            opt(&s.color_hex),
            s.diameter_mm.normalize().to_string(),
            s.status.as_str().to_string(),
            opt(&s.location_name),
            s.spool_count.to_string(),
            s.initial_weight_g.normalize().to_string(),
            s.remaining_weight_g.normalize().to_string(),
            dec(s.tare_weight_g),
            s.is_refill.to_string(),
            dec(s.purchase_price),
            guard(&s.currency),
            s.purchase_date.map(|d| d.to_string()).unwrap_or_default(),
            opt(&s.vendor),
            s.acquisition.as_str().to_string(),
            s.discounted.to_string(),
            opt(&s.discount_note),
            opt(&s.lot_number),
            opt(&s.notes),
            s.finish.map(|f| f.as_str().to_string()).unwrap_or_default(),
            // Every color of a filament with several; one color is in color_hex.
            if s.color_hexes.len() > 1 {
                s.color_hexes.join(" ")
            } else {
                String::new()
            },
            s.multi_color
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
        ])
        .map_err(csv_err)?;
    }
    let bytes = w
        .into_inner()
        .map_err(|e| AppError::Internal(anyhow::anyhow!("{e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::Internal(e.into()))
}

/// One row, read and checked, waiting to be added.
struct Row {
    spool: CreateSpool,
    location: Option<String>,
}

/// Adds a spool for each row, all of them or none. Every row is checked
/// first, and if any has a problem, nothing is added and the error lists
/// the problems by line. Then the spools, and the locations named in the
/// file that you don't have, are added in one transaction: if the database
/// refuses a row after all, the rows before it are undone with it.
pub async fn import(pool: &Db, me: Uuid, text: &str) -> AppResult<usize> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| AppError::BadRequest(format!("can't read the CSV file: {e}")))?
        .iter()
        .map(|h| h.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
        .collect();
    let unknown: Vec<&str> = headers
        .iter()
        .map(String::as_str)
        .filter(|h| !h.is_empty() && !COLUMNS.contains(h))
        .collect();
    if !unknown.is_empty() {
        return Err(AppError::BadRequest(format!(
            "unknown columns: {}. The columns are: {}",
            unknown.join(", "),
            COLUMNS.join(", ")
        )));
    }
    let missing: Vec<&str> = REQUIRED
        .iter()
        .copied()
        .filter(|c| !headers.iter().any(|h| h == c))
        .collect();
    if !missing.is_empty() {
        return Err(AppError::BadRequest(format!(
            "the file needs these columns: {}",
            missing.join(", ")
        )));
    }

    let known_materials = lookups::material_codes(pool).await?;

    let mut rows = Vec::new();
    let mut problems = Vec::new();
    for (i, record) in reader.records().enumerate() {
        // Line 1 is the header.
        let line = i + 2;
        if rows.len() + problems.len() >= MAX_ROWS {
            return Err(AppError::BadRequest(format!(
                "a file can add up to {MAX_ROWS} spools"
            )));
        }
        let record = match record {
            Ok(r) => r,
            Err(e) => {
                problems.push(format!("Line {line}: {e}"));
                continue;
            }
        };
        let cells: HashMap<&str, &str> = headers
            .iter()
            .map(String::as_str)
            .zip(record.iter())
            .filter(|(_, v)| !v.is_empty())
            .collect();
        if cells.is_empty() {
            continue;
        }
        match read_row(&cells, &known_materials) {
            Ok(row) => rows.push((line, row)),
            Err(e) => problems.push(format!("Line {line}: {e}")),
        }
    }
    // A label code is on one spool: not on two rows of the file.
    let mut labels: HashMap<String, usize> = HashMap::new();
    for (line, row) in &rows {
        if let Some(code) = &row.spool.label_code
            && let Some(first) = labels.insert(code.to_lowercase(), *line)
        {
            problems.push(format!(
                "Line {line}: label_code {code} is also on line {first}"
            ));
            labels.insert(code.to_lowercase(), first);
        }
    }
    if !problems.is_empty() {
        return Err(nothing_added(&problems));
    }
    if rows.is_empty() {
        return Err(AppError::BadRequest("the file has no spools".into()));
    }

    // Locations by name: yours first, then ones shared with you to edit.
    let mut locations: HashMap<String, Uuid> = HashMap::new();
    let mut known = lookups::list_locations(pool, me).await?;
    known.sort_by_key(|l| l.access != Access::Owner);
    for l in known.into_iter().filter(|l| l.access != Access::View) {
        locations.entry(l.name.to_lowercase()).or_insert(l.id);
    }
    // Whose inventory each of those is: a spool added to a location shared
    // with you belongs to the location's owner.
    let mut owners: HashMap<Uuid, Uuid> = HashMap::new();
    for (_, row) in &rows {
        if let Some(id) = row
            .location
            .as_ref()
            .and_then(|name| locations.get(&name.to_lowercase()))
            && !owners.contains_key(id)
        {
            let owner = lookups::editable_location_owner(pool, me, *id).await?;
            owners.insert(*id, owner);
        }
    }
    // Label codes already on a spool, which the database would refuse.
    let mut used: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (line, row) in &rows {
        let Some(code) = &row.spool.label_code else {
            continue;
        };
        let owner = row
            .location
            .as_ref()
            .and_then(|name| locations.get(&name.to_lowercase()))
            .and_then(|id| owners.get(id))
            .copied()
            .unwrap_or(me);
        if let Entry::Vacant(codes) = used.entry(owner) {
            codes.insert(spools::label_codes(pool, owner).await?);
        }
        if used[&owner].contains(&code.to_lowercase()) {
            problems.push(format!(
                "Line {line}: label_code {code} is already on another spool"
            ));
        }
    }
    if !problems.is_empty() {
        return Err(nothing_added(&problems));
    }

    let mut tx = pool.begin().await?;
    let count = rows.len();
    for (line, mut row) in rows {
        let added: AppResult<Uuid> = async {
            let mut owner = me;
            if let Some(name) = &row.location {
                let id = match locations.get(&name.to_lowercase()) {
                    Some(id) => *id,
                    None => {
                        let id = lookups::create_location_in(&mut tx, me, name).await?;
                        locations.insert(name.to_lowercase(), id);
                        id
                    }
                };
                owner = owners.get(&id).copied().unwrap_or(me);
                row.spool.location_id = Some(id);
            }
            spools::create_spool_in(&mut tx, owner, row.spool)
                .await
                .map(|(spool_id, _)| spool_id)
        }
        .await;
        // The transaction is dropped with the error, which undoes the rows
        // before this one.
        added.map_err(|e| row_refused(line, e))?;
    }
    tx.commit().await?;
    Ok(count)
}

/// The error for a file with problems: the first ten, and how many more.
fn nothing_added(problems: &[String]) -> AppError {
    let more = problems.len().saturating_sub(10);
    let mut msg = format!(
        "nothing was added. {}",
        problems[..problems.len().min(10)].join("; ")
    );
    if more > 0 {
        msg.push_str(&format!("; and {more} more"));
    }
    AppError::BadRequest(msg)
}

/// The error for a row the database refused although it read well: it
/// names the line, like the problems found by reading. A fault that isn't
/// about the row's values (the database is unreachable) stays what it is.
fn row_refused(line: usize, e: AppError) -> AppError {
    use sqlx::error::ErrorKind;
    let why = match &e {
        AppError::Database(sqlx::Error::Database(db)) => match db.kind() {
            ErrorKind::UniqueViolation => {
                "it has something another spool already has, such as its label_code".to_string()
            }
            ErrorKind::ForeignKeyViolation
            | ErrorKind::CheckViolation
            | ErrorKind::NotNullViolation => format!(
                "one of its values isn't allowed ({})",
                db.constraint().unwrap_or(db.message())
            ),
            _ => return e,
        },
        AppError::Database(_) | AppError::Internal(_) => return e,
        other => other.to_string(),
    };
    AppError::BadRequest(format!("nothing was added. Line {line}: {why}"))
}

fn read_row(cells: &HashMap<&str, &str>, known_materials: &[String]) -> Result<Row, String> {
    // Text cells lose the `'` an export put in front of formula-like text.
    let text = |k: &str| cells.get(k).map(|v| unguard(v).to_string());
    let required = |k: &str| text(k).ok_or_else(|| format!("{k} is empty"));
    let number = |k: &str| -> Result<Option<Decimal>, String> {
        cells
            .get(k)
            .map(|v| {
                Decimal::from_str(&v.replace(',', ""))
                    .map_err(|_| format!("{k} isn't a number ({v})"))
            })
            .transpose()
    };

    // A material by its code. One the list doesn't have is added with the
    // spool, so only a cell that can't be a code is refused.
    let material = required("material")?;
    let material = materials::normalize_code(&material)
        .filter(|code| known_materials.contains(code))
        .or_else(|| materials::from_code(&material))
        .ok_or_else(|| {
            format!(
                "material isn't a material code like PETG-CF: use letters, digits, + and - \
                 ({material})"
            )
        })?;
    let color_hex = match cells.get("color_hex") {
        Some(h) => Some(
            normalize_hex(h)
                .ok_or_else(|| format!("color_hex isn't a color like #1A2B3C ({h})"))?,
        ),
        None => None,
    };
    // Every color of a filament with several, with spaces, commas or
    // semicolons between.
    let color_hexes = match cells.get("color_hexes") {
        Some(list) => {
            let colors = list
                .split([' ', ',', ';', '|'])
                .filter(|h| !h.is_empty())
                .map(|h| {
                    normalize_hex(h).ok_or_else(|| {
                        format!("color_hexes has something that isn't a color like #1A2B3C ({h})")
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if colors.len() > MAX_COLORS {
                return Err(format!("color_hexes takes up to {MAX_COLORS} colors"));
            }
            Some(colors)
        }
        None => None,
    };
    // Empty: guessed from the names, as when adding a spool by hand.
    let finish = match cells.get("finish").map(|v| v.to_ascii_lowercase()) {
        None => None,
        Some(v) if v == "none" || v == "unknown" => Some(None),
        Some(v) => Some(Some(Finish::from_str(&v).map_err(|_| {
            format!(
                "finish must be one of {}, or none ({v})",
                Finish::ALL.map(Finish::as_str).join(", ")
            )
        })?)),
    };
    let multi_color = match cells.get("multi_color").map(|v| v.to_ascii_lowercase()) {
        None => None,
        Some(v) => Some(Some(MultiColor::from_str(&v).map_err(|_| {
            format!("multi_color must be coextruded or gradient ({v})")
        })?)),
    };
    let diameter = number("diameter_mm")?.unwrap_or(Decimal::new(175, 2));
    if ![
        Decimal::new(175, 2),
        Decimal::new(285, 2),
        Decimal::new(3, 0),
    ]
    .contains(&diameter)
    {
        return Err(format!("diameter_mm must be 1.75, 2.85 or 3 ({diameter})"));
    }
    let initial = number("initial_weight_g")?.ok_or("initial_weight_g is empty")?;
    if initial <= Decimal::ZERO {
        return Err("initial_weight_g must be more than 0".into());
    }
    let spool_count = match cells.get("spool_count") {
        None => 1,
        Some(v) => v
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_SPOOL_COUNT).contains(n))
            .ok_or(format!(
                "spool_count must be a whole number from 1 to {MAX_SPOOL_COUNT} ({v})"
            ))?,
    };
    let remaining = number("remaining_weight_g")?;
    if let Some(r) = remaining
        && (r < Decimal::ZERO || r > initial * Decimal::from(spool_count) * Decimal::new(11, 1))
    {
        return Err(format!(
            "remaining_weight_g must be between 0 and a little over initial_weight_g \
             times spool_count ({r})"
        ));
    }
    let status = match cells.get("status") {
        Some(v) => SpoolStatus::from_str(&v.to_ascii_lowercase()).map_err(|_| {
            format!("status must be sealed, active, drying, empty or archived ({v})")
        })?,
        None => SpoolStatus::Sealed,
    };
    let acquisition = match cells.get("acquisition") {
        Some(v) => AcquisitionKind::from_str(&v.to_ascii_lowercase())
            .map_err(|_| format!("acquisition must be bought, gift or other ({v})"))?,
        None => AcquisitionKind::Bought,
    };
    let yes_no = |name: &str| match cells.get(name).map(|v| v.to_ascii_lowercase()) {
        None => Ok(false),
        Some(v) if ["true", "yes", "y", "1"].contains(&v.as_str()) => Ok(true),
        Some(v) if ["false", "no", "n", "0"].contains(&v.as_str()) => Ok(false),
        Some(v) => Err(format!("{name} must be true or false ({v})")),
    };
    let discounted = yes_no("discounted")?;
    let is_refill = yes_no("refill")?;
    let purchase_date = cells
        .get("purchase_date")
        .map(|v| {
            NaiveDate::from_str(v)
                .map_err(|_| format!("purchase_date must look like 2026-11-28 ({v})"))
        })
        .transpose()?;
    let currency = text("currency").map(|c| c.to_ascii_uppercase());
    if let Some(c) = &currency
        && !(c.len() == 3 && c.chars().all(|ch| ch.is_ascii_uppercase()))
    {
        return Err(format!(
            "currency must be a three-letter code like USD ({c})"
        ));
    }
    let label_code = text("label_code");
    if let Some(l) = &label_code
        && !(l.len() <= 16 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    {
        return Err(format!(
            "label_code must be up to 16 letters, digits or dashes ({l})"
        ));
    }

    let mut filament = NewFilament {
        is_abrasive: None,
        brand_name: required("brand")?,
        material_code: material,
        product_name: text("product"),
        color_name: required("color")?,
        color_hex,
        color_hex_secondary: None,
        color_hexes,
        multi_color,
        finish,
        diameter_mm: diameter,
        nominal_weight_g: None,
        typical_tare_g: None,
        specs: Default::default(),
        source_url: None,
        image_url: None,
        spec_source: Default::default(),
        scrape_raw: None,
    };
    filament.normalize();
    Ok(Row {
        spool: CreateSpool {
            filament_id: None,
            filament: Some(filament),
            label_code,
            location_id: None,
            status,
            initial_weight_g: initial,
            remaining_weight_g: remaining,
            tare_weight_g: number("tare_weight_g")?,
            is_refill,
            spool_count,
            purchase_price: number("purchase_price")?,
            currency,
            purchase_date,
            vendor: text("vendor"),
            acquisition,
            discounted,
            discount_note: if discounted {
                text("discount_note")
            } else {
                None
            },
            lot_number: text("lot_number"),
            notes: text("notes"),
            barcodes: Vec::new(),
        },
        location: text("location"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_like_text_is_guarded_and_comes_back() {
        for (cell, written) in [
            (
                "=HYPERLINK(\"http://evil.test\")",
                "'=HYPERLINK(\"http://evil.test\")",
            ),
            ("+1 spare", "'+1 spare"),
            ("-20% promo", "'-20% promo"),
            ("@SUM(A1)", "'@SUM(A1)"),
            ("\t=1+1", "'\t=1+1"),
            ("\r=1+1", "'\r=1+1"),
            // Already looks guarded: guarded again, so it reads back as it was.
            ("'=1+1", "''=1+1"),
            ("''-x", "'''-x"),
            // Nothing a spreadsheet would run.
            ("Polymaker", "Polymaker"),
            ("PLA+", "PLA+"),
            ("a=b", "a=b"),
            ("'quoted'", "'quoted'"),
            ("'", "'"),
            (" =spaced", " =spaced"),
            ("#00AE42", "#00AE42"),
            ("", ""),
        ] {
            assert_eq!(guard(cell), written, "{cell:?}");
            assert_eq!(unguard(&guard(cell)), cell, "{cell:?}");
        }
        // Text nobody guarded keeps its apostrophe.
        assert_eq!(unguard("'t Hart"), "'t Hart");
    }
}
