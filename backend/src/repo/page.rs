//! Long lists in pages. A list endpoint returns at most its page size; when
//! there is more it also hands out a cursor (the `X-Next-Cursor` response
//! header), and the same request with `cursor=<that>` returns what comes
//! next. A cursor says where the last page ended by the values it ended on
//! (a keyset), never by a count of rows, so rows added or removed while
//! paging are neither skipped nor shown twice.

use crate::error::{AppError, AppResult};
use chrono::{DateTime, SecondsFormat, Utc};
use uuid::Uuid;

/// One page of a list.
#[derive(Debug, Clone)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Where the next page starts; None on the last page.
    pub next_cursor: Option<String>,
    /// How many rows match in all, where the list counts them.
    pub total: Option<i64>,
}

impl<T> Page<T> {
    /// A list that fits in one page.
    pub fn whole(items: Vec<T>) -> Self {
        Self {
            total: Some(items.len() as i64),
            items,
            next_cursor: None,
        }
    }
}

/// Clamps a requested page size: `default` when none is asked for, never
/// under 1 or over `max`.
pub fn size(limit: Option<i64>, default: i64, max: i64) -> i64 {
    limit.unwrap_or(default).clamp(1, max)
}

/// Rows read with one more than the page holds: cuts the extra off and says
/// whether there was one, which is whether another page follows.
pub fn cut<T>(rows: &mut Vec<T>, limit: i64) -> bool {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    more
}

/// A cursor from the values a page ended on. Opaque to clients: plain
/// letters and digits, safe in a query string and a header.
pub fn encode(parts: &[&str]) -> String {
    parts
        .join("\n")
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn invalid() -> AppError {
    AppError::BadRequest("that cursor isn't one this list gave out; start again without it".into())
}

/// The `n` values of a cursor made by [`encode`].
pub fn decode(cursor: &str, n: usize) -> AppResult<Vec<String>> {
    let c = cursor.trim();
    if !c.len().is_multiple_of(2) || c.len() > 4096 || !c.is_ascii() {
        return Err(invalid());
    }
    let bytes: Vec<u8> = (0..c.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&c[i..i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())?;
    let text = String::from_utf8(bytes).map_err(|_| invalid())?;
    let parts: Vec<String> = text.split('\n').map(str::to_string).collect();
    if parts.len() != n {
        return Err(invalid());
    }
    Ok(parts)
}

/// A time as a cursor value, exactly as it is.
pub fn time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// A cursor that ends on a time and an id: the usual key of a list that
/// shows the newest first.
pub fn time_id(at: DateTime<Utc>, id: Uuid) -> String {
    encode(&[&time(at), &id.to_string()])
}

/// Reads a [`time_id`] cursor.
pub fn parse_time_id(cursor: &str) -> AppResult<(DateTime<Utc>, Uuid)> {
    let parts = decode(cursor, 2)?;
    let at = DateTime::parse_from_rfc3339(&parts[0])
        .map_err(|_| invalid())?
        .with_timezone(&Utc);
    let id = Uuid::parse_str(&parts[1]).map_err(|_| invalid())?;
    Ok((at, id))
}

/// A cursor that ends on a row's id, with how many rows came before the
/// next page as a fallback: for a list whose order is worked out here
/// rather than in SQL. The next page starts after that row wherever it now
/// is; if the row is gone, where it was.
pub fn after_id(id: Uuid, seen: usize) -> String {
    encode(&[&id.to_string(), &seen.to_string()])
}

/// Where the page after an [`after_id`] cursor starts in `ids`, the whole
/// list's ids in order.
pub fn start_after(cursor: Option<&str>, ids: impl Iterator<Item = Uuid>) -> AppResult<usize> {
    let Some(cursor) = cursor.filter(|c| !c.trim().is_empty()) else {
        return Ok(0);
    };
    let parts = decode(cursor, 2)?;
    let id = Uuid::parse_str(&parts[0]).map_err(|_| invalid())?;
    let seen: usize = parts[1].parse().map_err(|_| invalid())?;
    let mut count = 0;
    for (i, other) in ids.enumerate() {
        if other == id {
            return Ok(i + 1);
        }
        count = i + 1;
    }
    // The row itself was one of the `seen`, and is no longer in the list:
    // the row that followed it now stands where it stood.
    Ok(seen.saturating_sub(1).min(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip() {
        let at = DateTime::parse_from_rfc3339("2026-03-01T10:20:30.123456Z")
            .unwrap()
            .with_timezone(&Utc);
        let id = Uuid::now_v7();
        let c = time_id(at, id);
        assert!(c.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(parse_time_id(&c).unwrap(), (at, id));
        // Anything else is refused, not guessed at.
        for bad in [
            "",
            "zz",
            "abc",
            &encode(&["only one"]),
            &encode(&["a", "b"]),
        ] {
            assert!(parse_time_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_next_page_starts_after_the_row_it_ended_on() {
        let ids: Vec<Uuid> = (0..5).map(|_| Uuid::now_v7()).collect();
        let all = || ids.iter().copied();
        assert_eq!(start_after(None, all()).unwrap(), 0);
        assert_eq!(start_after(Some(""), all()).unwrap(), 0);
        let c = after_id(ids[1], 2);
        assert_eq!(start_after(Some(&c), all()).unwrap(), 2);
        // A row added before it moves the start along with it.
        let grown = std::iter::once(Uuid::now_v7()).chain(all());
        assert_eq!(start_after(Some(&c), grown).unwrap(), 3);
        // The row is gone: carry on with the one that followed it, which
        // now stands in its place.
        let gone: Vec<Uuid> = ids.iter().copied().filter(|i| *i != ids[1]).collect();
        let start = start_after(Some(&c), gone.iter().copied()).unwrap();
        assert_eq!(gone[start], ids[2]);
        assert_eq!(
            start_after(Some(&after_id(Uuid::now_v7(), 99)), all()).unwrap(),
            5
        );
    }

    #[test]
    fn page_sizes() {
        assert_eq!(size(None, 50, 500), 50);
        assert_eq!(size(Some(0), 50, 500), 1);
        assert_eq!(size(Some(9999), 50, 500), 500);
        let mut rows = vec![1, 2, 3];
        assert!(cut(&mut rows, 2));
        assert_eq!(rows, [1, 2]);
        assert!(!cut(&mut rows, 2));
    }
}
