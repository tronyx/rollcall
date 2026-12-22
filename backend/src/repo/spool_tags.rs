//! The NFC tags on spools, by serial number (UID). A spool can have
//! several, and a tag is on one of its owner's spools at a time, so a
//! phone or a scale that reads only the serial finds the spool.

use super::{activity::spool_name, spool_access, spool_visible, spools};
use crate::{
    db::{Db, Tx, q},
    error::{AppError, AppResult},
    models::{Access, SpoolView},
};
use std::collections::HashMap;
use uuid::Uuid;

/// "04:a2:3b..." → "04A23B...": hex digits only, upper case, the way
/// Spoolman keeps a spool's `card_uids` too. None if it isn't hex.
pub fn normalize(raw: &str) -> Option<String> {
    let hex: String = raw
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | ' '))
        .collect::<String>()
        .to_ascii_uppercase();
    (!hex.is_empty() && hex.len() <= 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then_some(hex)
}

/// `raw` as a serial, or a 400 saying what one looks like.
pub fn parse(raw: &str) -> AppResult<String> {
    normalize(raw).ok_or_else(|| {
        AppError::BadRequest("A tag's serial number is in hex, like 04:A2:3B:4C.".into())
    })
}

/// The spool you can see with this tag (already normalized): your own
/// first, then one shared with you.
pub async fn find(pool: &Db, me: Uuid, uid: &str) -> AppResult<Option<Uuid>> {
    let ids: Vec<Uuid> = pool
        .column(
            q(format!(
                "SELECT s.id FROM spool_tags t JOIN spools s ON s.id = t.spool_id \
                 WHERE t.uid = $1 AND {} \
                 ORDER BY (s.owner_id = $2) DESC, s.updated_at DESC LIMIT 1",
                spool_visible("s.owner_id", "s.location_id", "$2")
            ))
            .bind(uid)
            .bind(me),
        )
        .await?;
    Ok(ids.into_iter().next())
}

/// The spool of the owner's that has the tag, if any.
async fn holder(tx: &mut Tx, owner: Uuid, uid: &str) -> AppResult<Option<Uuid>> {
    let on: Option<(Uuid,)> = tx
        .opt(
            q("SELECT spool_id FROM spool_tags WHERE owner_id = $1 AND uid = $2")
                .bind(owner)
                .bind(uid),
        )
        .await?;
    Ok(on.map(|(id,)| id))
}

/// Whether `me` may change spool `id`.
async fn can_edit(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<bool> {
    let access: Option<(Option<String>,)> = tx
        .opt(
            q(format!(
                "SELECT {} FROM spools s WHERE s.id = $1",
                spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(id)
            .bind(me),
        )
        .await?;
    Ok(access
        .and_then(|(a,)| Access::parse(a.as_deref()))
        .is_some_and(|a| a.can_edit()))
}

/// A tag on a spool `me` can't change stays there: taking it off would
/// change that spool. Said without naming the spool, which `me` may not see.
fn not_yours() -> AppError {
    AppError::Forbidden("That tag is on a spool you can't change.".into())
}

/// Whether the error is the tag's row written at the same moment by
/// another request.
fn written_meanwhile(e: &AppError) -> bool {
    matches!(e, AppError::Database(sqlx::Error::Database(db))
        if db.kind() == sqlx::error::ErrorKind::UniqueViolation)
}

/// Puts the tag on the spool, taking it off any other of the owner's
/// spools, which `me` must be able to change too. A tag already on it stays
/// as it was. For callers that have already checked `me` may change `spool`.
pub(crate) async fn put(
    tx: &mut Tx,
    me: Uuid,
    owner: Uuid,
    spool: Uuid,
    uid: &str,
) -> AppResult<()> {
    match holder(tx, owner, uid).await? {
        Some(on) if on == spool => return Ok(()),
        Some(on) if !can_edit(tx, me, on).await? => return Err(not_yours()),
        Some(_) => {
            tx.run(
                q("DELETE FROM spool_tags WHERE owner_id = $1 AND uid = $2")
                    .bind(owner)
                    .bind(uid),
            )
            .await?;
        }
        None => {}
    }
    tx.run(
        q("INSERT INTO spool_tags (owner_id, uid, spool_id) VALUES ($1, $2, $3)")
            .bind(owner)
            .bind(uid)
            .bind(spool),
    )
    .await?;
    Ok(())
}

/// Links the tag to the spool. When it's on another of the owner's spools
/// it moves only with `move_it`; otherwise the answer is a 409 naming that
/// spool, so the app can ask first. A tag on a spool `me` can't change is
/// refused (403) either way.
pub async fn link(pool: &Db, me: Uuid, id: Uuid, raw: &str, move_it: bool) -> AppResult<SpoolView> {
    let owner = spools::require_edit(pool, me, id).await?;
    let uid = parse(raw)?;
    // Linked at the same moment by another request (PostgreSQL and MySQL,
    // where two can run at once; SQLite runs them one after the other), the
    // row is there on the second try, which then answers as if it had come
    // after.
    let first = try_link(pool, me, owner, id, &uid, move_it).await;
    match first {
        Err(e) if written_meanwhile(&e) => try_link(pool, me, owner, id, &uid, move_it).await?,
        other => other?,
    }
    spools::get_spool(pool, me, id).await
}

async fn try_link(
    pool: &Db,
    me: Uuid,
    owner: Uuid,
    id: Uuid,
    uid: &str,
    move_it: bool,
) -> AppResult<()> {
    // It reads, then writes: on SQLite it must be a writer from the start.
    let mut tx = pool.begin_write().await?;
    if let Some(other) = holder(&mut tx, owner, uid).await?
        && other != id
    {
        if !can_edit(&mut tx, me, other).await? {
            return Err(not_yours());
        }
        if !move_it {
            drop(tx);
            let name = spool_name(&spools::get_spool(pool, me, other).await?);
            return Err(AppError::Ask {
                code: "tag_on_other_spool",
                message: format!("That tag is on {name}."),
                data: serde_json::json!({ "spool": { "id": other, "name": name } }),
            });
        }
    }
    put(&mut tx, me, owner, id, uid).await?;
    tx.commit().await?;
    Ok(())
}

/// Takes the tag off the spool. Not found if it isn't on it.
pub async fn unlink(pool: &Db, me: Uuid, id: Uuid, raw: &str) -> AppResult<SpoolView> {
    spools::require_edit(pool, me, id).await?;
    let uid = normalize(raw).ok_or(AppError::NotFound("tag"))?;
    let gone = pool
        .run(
            q("DELETE FROM spool_tags WHERE spool_id = $1 AND uid = $2")
                .bind(id)
                .bind(uid),
        )
        .await?;
    if gone == 0 {
        return Err(AppError::NotFound("tag"));
    }
    spools::get_spool(pool, me, id).await
}

/// Fills in each spool's tags, oldest first, in one read per owner.
pub(crate) async fn attach(pool: &Db, rows: &mut [SpoolView]) -> AppResult<()> {
    let mut owners: Vec<Uuid> = rows.iter().map(|s| s.owner_id).collect();
    owners.sort_unstable();
    owners.dedup();
    let mut by_spool: HashMap<Uuid, Vec<String>> = HashMap::new();
    for owner in owners {
        let tags: Vec<(Uuid, String)> = pool
            .all(
                q("SELECT spool_id, uid FROM spool_tags WHERE owner_id = $1 \
                   ORDER BY created_at, uid")
                .bind(owner),
            )
            .await?;
        for (spool, uid) in tags {
            by_spool.entry(spool).or_default().push(uid);
        }
    }
    for s in rows.iter_mut() {
        if let Some(v) = by_spool.remove(&s.id) {
            s.tag_uids = v;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn a_serial_has_one_form() {
        assert_eq!(normalize("04:a2:3b:4c").as_deref(), Some("04A23B4C"));
        assert_eq!(normalize("04-A2 3b4C").as_deref(), Some("04A23B4C"));
        assert_eq!(normalize("zz"), None);
        assert_eq!(normalize(" : "), None);
        assert_eq!(normalize(&"A".repeat(65)), None);
    }
}
