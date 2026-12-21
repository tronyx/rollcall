//! `GET /api/spools` in pages, and the counts the dashboard shows over the
//! whole list (`GET /api/spools/summary`).
//!
//! Every filter of [`SpoolFilter`] is applied by the database. What can't
//! be said in SQL that all three databases run (which color family a
//! swatch belongs to, whether a spool is due for drying, the color order)
//! is worked out here, over a narrow read of the matching spools: an id and
//! the few values those need, never the whole rows. The page's own spools
//! are then read in full. A cursor names the spool the last page ended on,
//! so the next page starts after it wherever it now is.

use super::{
    page::{self, Page},
    spools::{self, ListKey, SPOOL_FROM_ORDERED, dry_by, spool_where, yours_first},
};
use crate::{
    db::{Db, Dec, now, q},
    error::{AppError, AppResult},
    models::{SpoolFilter, SpoolStatus, SpoolView},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The most spools one answer holds, and how many it holds when the
/// request gives no `limit`.
pub const MAX_PAGE: i64 = 5000;

/// How a spool list is ordered. Yours always come before spools shared
/// with you, each other owner's together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpoolSort {
    /// Status (open, drying, sealed, then used up), brand, material, color.
    #[default]
    Default,
    /// Least left first.
    Remaining,
    /// Most recently changed first.
    Recent,
    /// Around the color wheel, greys and unknown colors last.
    Color,
}

/// Whose spools: all you can see, only yours, or only those shared with you.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
    #[default]
    All,
    Mine,
    Shared,
}

/// What `GET /api/spools` takes besides the filters of [`SpoolFilter`].
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct SpoolPaging {
    /// How many to return, at most 5000 ([`MAX_PAGE`]). Left out: all of
    /// them, up to that many.
    pub limit: Option<i64>,
    /// The `X-Next-Cursor` of the page before.
    pub cursor: Option<String>,
    #[serde(default)]
    #[param(inline)]
    pub sort: SpoolSort,
    /// Only spools whose color is in this family: `red`, `orange`, `yellow`,
    /// `green`, `blue`, `purple`, `pink`, `brown`, `black`, `grey`, `white`.
    pub hue: Option<String>,
    /// Only open spools that are due for drying.
    #[serde(default)]
    pub needs_drying: bool,
    /// `mine` or `shared`; left out, both.
    #[serde(default)]
    #[param(inline)]
    pub owner: Whose,
}

/// `GET /api/spools/summary`: counts over every spool the filters match,
/// for showing beside a list that is only partly loaded.
#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
pub struct SpoolSummary {
    /// Spools the list would show, with `hue`, `needs_drying` and `owner`
    /// applied.
    pub total: i64,
    /// Before those three narrow it, as the counts below are: yours, the
    /// ones shared with you, and the ones due for drying.
    pub mine: i64,
    pub shared: i64,
    pub needs_drying: i64,
    /// The color families that have a spool, in color-wheel order.
    pub hues: Vec<&'static str>,
}

/// The color families, as the dashboard's chips name them.
pub const HUES: [&str; 11] = [
    "red", "orange", "yellow", "green", "blue", "purple", "pink", "brown", "black", "grey", "white",
];

/// `#RRGGBB` as hue (degrees), saturation and lightness.
fn hsl(hex: Option<&str>) -> Option<(f64, f64, f64)> {
    let h = hex?.trim().trim_start_matches('#');
    if h.len() < 6 || !h.is_char_boundary(6) {
        return None;
    }
    let c = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    let (r, g, b) = (c(0)?, c(2)?, c(4)?);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return Some((0.0, 0.0, l));
    }
    let sat = d / (1.0 - (2.0 * l - 1.0).abs());
    let hue = if max == r {
        ((g - b) / d + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    Some((hue * 60.0, sat, l))
}

/// Which color chip a swatch belongs to; None without a color. The same
/// rules as `colorFamily` in the web app's `spoolList.ts`.
pub fn color_family(hex: Option<&str>) -> Option<&'static str> {
    let (h, s, l) = hsl(hex)?;
    Some(if l < 0.13 {
        "black"
    } else if l > 0.9 {
        "white"
    } else if s < 0.15 {
        if l < 0.3 {
            "black"
        } else if l > 0.8 {
            "white"
        } else {
            "grey"
        }
    } else if !(15.0..345.0).contains(&h) {
        if l < 0.3 { "brown" } else { "red" }
    } else if h < 45.0 {
        if l < 0.4 || s < 0.45 {
            "brown"
        } else {
            "orange"
        }
    } else if h < 70.0 {
        if l < 0.3 { "brown" } else { "yellow" }
    } else if h < 170.0 {
        "green"
    } else if h < 255.0 {
        "blue"
    } else if h < 290.0 {
        "purple"
    } else {
        "pink"
    })
}

/// Where a color sorts: hue then lightness, with greys and unknown colors
/// last. The same as `colorKey` in the web app's `spoolList.ts`.
fn color_key(hex: Option<&str>) -> f64 {
    let Some(h) = hex.map(|h| h.trim().trim_start_matches('#')) else {
        return 1e6;
    };
    if h.len() < 6 || !h.is_char_boundary(6) {
        return 1e6;
    }
    let c = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    let (Some(r), Some(g), Some(b)) = (c(0), c(2), c(4)) else {
        return 1e6;
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max - min < 0.08 {
        return 1e5 + (1.0 - l) * 100.0;
    }
    let d = max - min;
    let hue = if max == r {
        ((g - b) / d + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    hue * 1000.0 + (1.0 - l) * 100.0
}

/// One matching spool, as little of it as ordering and counting need.
#[derive(sqlx::FromRow)]
struct Slim {
    id: Uuid,
    /// Someone else's, in a location shared with you.
    shared: bool,
    owner_username: String,
    brand_name: String,
    material_code: String,
    color_name: String,
    created_at: DateTime<Utc>,
    status: SpoolStatus,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    updated_at: DateTime<Utc>,
    opened_at: Option<DateTime<Utc>>,
    last_dried_at: Option<DateTime<Utc>>,
    dry_after_days: Option<i32>,
    color_hex: Option<String>,
}

impl Slim {
    fn needs_drying(&self, at: DateTime<Utc>) -> bool {
        dry_by(
            self.status,
            self.dry_after_days,
            self.last_dried_at,
            self.opened_at,
        )
        .is_some_and(|d| d <= at)
    }
}

/// Every spool the filters match, in the list's usual order.
async fn scan(pool: &Db, me: Uuid, f: &SpoolFilter) -> AppResult<Vec<Slim>> {
    let (conditions, args) = spool_where(pool, me, None, None, f).await?;
    let (from, order) = SPOOL_FROM_ORDERED;
    let mut query = q(format!(
        r#"
        SELECT s.id, (s.owner_id <> $10) AS shared, u.username AS owner_username, s.status,
               b.name AS brand_name, m.code AS material_code, f.color_name, s.created_at,
               s.remaining_weight_g, s.updated_at, s.opened_at, s.last_dried_at,
               m.dry_after_days, f.color_hex
        {from}
        WHERE {conditions}
        {order}
        "#
    ));
    for arg in args {
        query = query.bind(arg);
    }
    Ok(pool.all(query).await?)
}

fn hue_of(p: &SpoolPaging) -> AppResult<Option<&'static str>> {
    let Some(wanted) = p.hue.as_deref().map(str::trim).filter(|h| !h.is_empty()) else {
        return Ok(None);
    };
    HUES.iter()
        .copied()
        .find(|h| h.eq_ignore_ascii_case(wanted))
        .map(Some)
        .ok_or_else(|| AppError::BadRequest(format!("hue is one of: {}", HUES.join(", "))))
}

/// Counts `rows`, then keeps the ones `hue`, `needs_drying` and `owner`
/// leave, in the order asked for.
fn narrow(
    mut rows: Vec<Slim>,
    p: &SpoolPaging,
    at: DateTime<Utc>,
) -> AppResult<(Vec<Slim>, SpoolSummary)> {
    let hue = hue_of(p)?;
    let mut summary = SpoolSummary::default();
    let mut seen = [false; HUES.len()];
    for r in &rows {
        if r.shared {
            summary.shared += 1;
        } else {
            summary.mine += 1;
        }
        if r.needs_drying(at) {
            summary.needs_drying += 1;
        }
        if let Some(i) =
            color_family(r.color_hex.as_deref()).and_then(|f| HUES.iter().position(|h| *h == f))
        {
            seen[i] = true;
        }
    }
    summary.hues = HUES
        .iter()
        .zip(seen)
        .filter_map(|(h, s)| s.then_some(*h))
        .collect();
    rows.retain(|r| {
        hue.is_none_or(|h| color_family(r.color_hex.as_deref()) == Some(h))
            && (!p.needs_drying || r.needs_drying(at))
            && match p.owner {
                Whose::All => true,
                Whose::Mine => !r.shared,
                Whose::Shared => r.shared,
            }
    });
    summary.total = rows.len() as i64;
    // The list's usual order is the default one, and decides between spools
    // that tie in another. Each owner's spools stay together in all of them.
    rows.sort_by_cached_key(|r| {
        ListKey::new(
            r.shared.then_some(r.owner_username.as_str()),
            r.status,
            &r.brand_name,
            &r.material_code,
            &r.color_name,
            r.created_at,
            r.id,
        )
    });
    match p.sort {
        SpoolSort::Default => {}
        SpoolSort::Remaining => {
            rows.sort_by_key(|r| r.remaining_weight_g);
        }
        SpoolSort::Recent => rows.sort_by_key(|r| std::cmp::Reverse(r.updated_at)),
        SpoolSort::Color => rows.sort_by(|a, b| {
            color_key(a.color_hex.as_deref()).total_cmp(&color_key(b.color_hex.as_deref()))
        }),
    }
    yours_first(&mut rows, |r| r.shared.then_some(r.owner_username.as_str()));
    Ok((rows, summary))
}

/// `GET /api/spools`: one page of the spools you can see that match.
pub async fn page_spools(
    pool: &Db,
    me: Uuid,
    f: &SpoolFilter,
    p: &SpoolPaging,
) -> AppResult<Page<SpoolView>> {
    let limit = page::size(p.limit, MAX_PAGE, MAX_PAGE) as usize;
    let (rows, summary) = narrow(scan(pool, me, f).await?, p, now())?;
    let start = page::start_after(p.cursor.as_deref(), rows.iter().map(|r| r.id))?;
    let end = (start + limit).min(rows.len());
    let ids: Vec<Uuid> = rows[start..end].iter().map(|r| r.id).collect();
    let items = spools::get_spools(pool, me, &ids).await?;
    let next_cursor = match ids.last() {
        Some(last) if end < rows.len() => Some(page::after_id(*last, end)),
        _ => None,
    };
    Ok(Page {
        items,
        next_cursor,
        total: Some(summary.total),
    })
}

/// `GET /api/spools/summary`: the counts over all of them.
pub async fn summary(
    pool: &Db,
    me: Uuid,
    f: &SpoolFilter,
    p: &SpoolPaging,
) -> AppResult<SpoolSummary> {
    Ok(narrow(scan(pool, me, f).await?, p, now())?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_families() {
        // The same answers as the web app's colorFamily tests.
        for (hex, family) in [
            ("#000000", "black"),
            ("#FFFFFF", "white"),
            ("#808080", "grey"),
            ("#dc2626", "red"),
            ("#f97316", "orange"),
            ("#facc15", "yellow"),
            ("#16a34a", "green"),
            ("#2563eb", "blue"),
            ("#9333ea", "purple"),
            ("#ec4899", "pink"),
            ("#92400e", "brown"),
        ] {
            assert_eq!(color_family(Some(hex)), Some(family), "{hex}");
        }
        assert_eq!(color_family(None), None);
        assert_eq!(color_family(Some("")), None);
        assert_eq!(color_family(Some("#zzzzzz")), None);
        assert_eq!(color_family(Some("#é00000")), None);
    }

    #[test]
    fn color_order() {
        // Around the wheel, then greys (light first), then no color.
        let mut all = [
            None,
            Some("#808080"),
            Some("#2563eb"),
            Some("#dc2626"),
            Some("#16a34a"),
        ];
        all.sort_by(|a, b| color_key(*a).total_cmp(&color_key(*b)));
        assert_eq!(
            all,
            [
                Some("#dc2626"),
                Some("#16a34a"),
                Some("#2563eb"),
                Some("#808080"),
                None
            ]
        );
    }

    fn slim(shared: bool, owner: &str, grams: i64, hex: Option<&str>) -> Slim {
        Slim {
            id: Uuid::now_v7(),
            shared,
            owner_username: owner.into(),
            brand_name: "Brand".into(),
            material_code: "PLA".into(),
            color_name: format!("Color {grams}"),
            created_at: now(),
            status: SpoolStatus::Sealed,
            remaining_weight_g: Decimal::from(grams),
            updated_at: now(),
            opened_at: None,
            last_dried_at: None,
            dry_after_days: None,
            color_hex: hex.map(str::to_string),
        }
    }

    #[test]
    fn counts_come_before_narrowing_and_yours_stay_first() {
        let rows = vec![
            slim(false, "me", 500, Some("#dc2626")),
            slim(false, "me", 100, Some("#2563eb")),
            slim(true, "zoe", 50, Some("#dc2626")),
            slim(true, "amy", 900, None),
        ];
        let p = SpoolPaging {
            sort: SpoolSort::Remaining,
            hue: Some("red".into()),
            ..Default::default()
        };
        let (kept, summary) = narrow(rows, &p, now()).unwrap();
        assert_eq!((summary.mine, summary.shared, summary.total), (2, 2, 2));
        assert_eq!(summary.hues, ["red", "blue"]);
        // Zoe's has less left, and still comes after yours.
        assert_eq!(
            kept.iter()
                .map(|r| r.owner_username.as_str())
                .collect::<Vec<_>>(),
            ["me", "zoe"]
        );
        let all = SpoolPaging {
            sort: SpoolSort::Remaining,
            ..Default::default()
        };
        let rows = vec![
            slim(true, "zoe", 50, None),
            slim(false, "me", 500, None),
            slim(true, "amy", 900, None),
            slim(false, "me", 100, None),
        ];
        let (kept, _) = narrow(rows, &all, now()).unwrap();
        assert_eq!(
            kept.iter()
                .map(|r| (r.owner_username.as_str(), r.remaining_weight_g))
                .collect::<Vec<_>>(),
            [
                ("me", Decimal::from(100)),
                ("me", Decimal::from(500)),
                ("amy", Decimal::from(900)),
                ("zoe", Decimal::from(50)),
            ]
        );
        // Unsorted, it is the list's usual order whatever order the rows
        // came in: yours, then the others' by name; then brand, material
        // and color, whatever their letter case, an open spool no sooner
        // than a sealed one of another brand.
        let mut rows = vec![
            slim(true, "Zoe", 1, None),
            slim(true, "amy", 2, None),
            slim(false, "me", 3, None),
            slim(false, "me", 4, None),
            slim(false, "me", 5, None),
            slim(false, "me", 6, None),
        ];
        rows[2].brand_name = "prusament".into();
        rows[3].brand_name = "Bambu Lab".into();
        rows[3].color_name = "red".into();
        rows[4].brand_name = "bambu lab".into();
        rows[4].color_name = "Blue".into();
        rows[5].brand_name = "Zeta".into();
        rows[5].status = SpoolStatus::Active;
        let (kept, _) = narrow(rows, &SpoolPaging::default(), now()).unwrap();
        assert_eq!(
            kept.iter()
                .map(|r| r.remaining_weight_g.to_string())
                .collect::<Vec<_>>(),
            ["5", "4", "3", "6", "2", "1"]
        );
        // The status decides only between spools of the same filament.
        let mut rows = vec![slim(false, "me", 1, None), slim(false, "me", 2, None)];
        for r in &mut rows {
            r.color_name = "Black".into();
        }
        rows[1].status = SpoolStatus::Active;
        let (kept, _) = narrow(rows, &SpoolPaging::default(), now()).unwrap();
        assert_eq!(
            kept.iter()
                .map(|r| r.remaining_weight_g.to_string())
                .collect::<Vec<_>>(),
            ["2", "1"]
        );
        assert!(
            narrow(
                Vec::new(),
                &SpoolPaging {
                    hue: Some("teal".into()),
                    ..Default::default()
                },
                now()
            )
            .is_err()
        );
    }
}
