//! Barcodes you've linked to a filament (a UPC or EAN on the box, or any
//! code), and what a scanned code is: a spool's label, or a linked filament.

use super::{filaments, spools};
use crate::{
    db::{Db, Tx, insert_ignore, now, q, upsert},
    error::{AppError, AppResult},
    models::{SpoolFilter, SpoolView},
};
use serde::Serialize;
use uuid::Uuid;

/// The longest code kept.
const MAX_CODE: usize = 64;

/// A scanned code as Rollcall keeps it: trimmed, and a 12-digit UPC-A as
/// the 13-digit EAN a scanner may also read it as.
pub fn normalize(code: &str) -> AppResult<String> {
    let c = code.trim();
    if c.is_empty() || c.len() > MAX_CODE || !c.chars().all(|ch| ch.is_ascii_graphic() && ch != '/')
    {
        return Err(AppError::BadRequest(
            "a barcode is 1 to 64 letters, digits or symbols".into(),
        ));
    }
    Ok(
        if c.len() == 12 && c.chars().all(|ch| ch.is_ascii_digit()) {
            format!("0{c}")
        } else {
            c.to_string()
        },
    )
}

/// The filament a code is linked to, for showing it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct LinkedFilament {
    pub id: Uuid,
    pub brand_name: String,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
}

/// `GET /api/barcodes/{code}`: what a scanned code is.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ScanResult {
    pub code: String,
    /// A spool you can see whose label code is this.
    pub spool_id: Option<Uuid>,
    /// The filament you linked the code to.
    pub filament: Option<LinkedFilament>,
    /// Your spools of that filament that aren't used up, fullest first.
    pub spools: Vec<SpoolView>,
    /// A spool of yours of that filament, used up ones included, that
    /// **Add another** ("Add spool(s)") starts from: your newest one.
    pub restock_from: Option<Uuid>,
    /// The catalog's filaments whose box carries the code, each with the
    /// size: only for a code that's neither a spool's label nor linked to
    /// one of your filaments. Two or more when the catalog has it on more
    /// than one filament.
    pub catalog: Vec<CatalogMatch>,
}

/// A filament of the catalog, and the size, whose box carries a code.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CatalogMatch {
    pub entry: crate::catalog::Entry,
    pub size: crate::catalog::Size,
}

async fn linked(pool: &Db, me: Uuid, code: &str) -> AppResult<Option<LinkedFilament>> {
    Ok(pool
        .opt(
            q(r#"
        SELECT f.id, b.name AS brand_name, m.code AS material_code, f.product_name,
               f.color_name, f.color_hex
        FROM filament_barcodes fb
        JOIN filaments f ON f.id = fb.filament_id
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE fb.owner_id = $1 AND fb.code = $2
        "#)
            .bind(me)
            .bind(code),
        )
        .await?)
}

pub async fn lookup(pool: &Db, me: Uuid, raw: &str) -> AppResult<ScanResult> {
    let code = normalize(raw)?;
    let label = raw.trim().to_lowercase();
    let mut by_label: Option<Uuid> = None;
    let all = spools::list_spools(
        pool,
        me,
        &SpoolFilter {
            include_empty: true,
            ..SpoolFilter::default()
        },
    )
    .await?;
    for s in &all {
        if s.label_code
            .as_deref()
            .is_some_and(|l| l.trim().to_lowercase() == label)
        {
            by_label = Some(s.id);
            break;
        }
    }
    let filament = linked(pool, me, &code).await?;
    let restock_from = filament.as_ref().and_then(|f| {
        all.iter()
            .filter(|s| s.filament_id == f.id && s.owner_id == me)
            .max_by_key(|s| s.created_at)
            .map(|s| s.id)
    });
    let mut of_it: Vec<SpoolView> = match &filament {
        Some(f) => all
            .into_iter()
            .filter(|s| {
                s.filament_id == f.id
                    && !matches!(
                        s.status,
                        crate::models::SpoolStatus::Empty | crate::models::SpoolStatus::Archived
                    )
            })
            .collect(),
        None => Vec::new(),
    };
    of_it.sort_by_key(|b| std::cmp::Reverse(b.remaining_weight_g));
    Ok(ScanResult {
        code,
        spool_id: by_label,
        filament,
        spools: of_it,
        restock_from,
        catalog: Vec::new(),
    })
}

/// Links codes to one of your filaments in the caller's transaction,
/// leaving a code you've linked already as it is and skipping one that
/// isn't a code.
pub(crate) async fn link_new_in(
    tx: &mut Tx,
    me: Uuid,
    filament_id: Uuid,
    codes: &[String],
) -> AppResult<()> {
    let sql = insert_ignore(
        tx.backend(),
        "INSERT INTO filament_barcodes (owner_id, code, filament_id, created_at) \
         VALUES ($1, $2, $3, $4)",
    );
    for code in codes.iter().filter_map(|c| normalize(c).ok()) {
        tx.run(
            q(sql.clone())
                .bind(me)
                .bind(code)
                .bind(filament_id)
                .bind(now()),
        )
        .await?;
    }
    Ok(())
}

/// Links a code to one of your filaments (replacing what it was linked to).
pub async fn link(pool: &Db, me: Uuid, raw: &str, filament_id: Uuid) -> AppResult<ScanResult> {
    let code = normalize(raw)?;
    filaments::require_owner(pool, me, filament_id).await?;
    let sql = upsert(
        pool.backend(),
        "INSERT INTO filament_barcodes (owner_id, code, filament_id, created_at) \
         VALUES ($1, $2, $3, $4)",
        "owner_id, code",
        &["filament_id", "created_at"],
    );
    pool.run(q(sql).bind(me).bind(&code).bind(filament_id).bind(now()))
        .await?;
    lookup(pool, me, &code).await
}

pub async fn unlink(pool: &Db, me: Uuid, raw: &str) -> AppResult<()> {
    let code = normalize(raw)?;
    let n = pool
        .run(
            q("DELETE FROM filament_barcodes WHERE owner_id = $1 AND code = $2")
                .bind(me)
                .bind(code),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("barcode"));
    }
    Ok(())
}

/// The codes linked to one of your filaments.
pub async fn of_filament(pool: &Db, me: Uuid, filament_id: Uuid) -> AppResult<Vec<String>> {
    Ok(pool
        .column(
            q(
                "SELECT code FROM filament_barcodes WHERE owner_id = $1 AND filament_id = $2 \
               ORDER BY created_at",
            )
            .bind(me)
            .bind(filament_id),
        )
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_codes() {
        assert_eq!(normalize(" 012345678905 ").unwrap(), "0012345678905");
        assert_eq!(normalize("4006381333931").unwrap(), "4006381333931");
        assert_eq!(normalize("RC-0042").unwrap(), "RC-0042");
        assert!(normalize("").is_err());
        assert!(normalize("a/b").is_err());
        assert!(normalize("has space").is_err());
        assert!(normalize(&"9".repeat(65)).is_err());
    }
}
