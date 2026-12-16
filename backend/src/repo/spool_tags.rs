//! The NFC tags on spools, by serial number (UID). A spool can have
//! several, and a tag is on one of its owner's spools at a time, so a
//! phone or a scale that reads only the serial finds the spool.

use super::{activity::spool_name, spool_access, spools};
use crate::{
    db::{Db, Tx, q},
    error::{AppError, AppResult},
    models::SpoolView,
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
                 WHERE t.uid = $1 AND {} IS NOT NULL \
                 ORDER BY (s.owner_id = $2) DESC, s.updated_at DESC LIMIT 1",
                spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(uid)
            .bind(me),
        )
        .await?;
    Ok(ids.into_iter().next())
}

/// Puts the tag on the spool, taking it off any other of the owner's
/// spools. A tag already on it stays as it was. For callers that have
/// already checked the spool may be changed.
pub(crate) async fn put(tx: &mut Tx, owner: Uuid, spool: Uuid, uid: &str) -> AppResult<()> {
    tx.run(
        q("DELETE FROM spool_tags WHERE owner_id = $1 AND uid = $2 AND spool_id <> $3")
            .bind(owner)
            .bind(uid)
            .bind(spool),
    )
    .await?;
    let there: Option<(Uuid,)> = tx
        .opt(
            q("SELECT spool_id FROM spool_tags WHERE owner_id = $1 AND uid = $2")
                .bind(owner)
                .bind(uid),
        )
        .await?;
    if there.is_none() {
        tx.run(
            q("INSERT INTO spool_tags (owner_id, uid, spool_id) VALUES ($1, $2, $3)")
                .bind(owner)
                .bind(uid)
                .bind(spool),
        )
        .await?;
    }
    Ok(())
}

/// Links the tag to the spool. When it's on another of the owner's spools
/// it moves only with `move_it`; otherwise the answer is a 409 naming that
/// spool, so the app can ask first.
pub async fn link(pool: &Db, me: Uuid, id: Uuid, raw: &str, move_it: bool) -> AppResult<SpoolView> {
    let owner = spools::require_edit(pool, me, id).await?;
    let uid = parse(raw)?;
    let on: Option<(Uuid,)> = pool
        .opt(
            q("SELECT spool_id FROM spool_tags WHERE owner_id = $1 AND uid = $2")
                .bind(owner)
                .bind(uid.as_str()),
        )
        .await?;
    match on {
        Some((other,)) if other == id => return spools::get_spool(pool, me, id).await,
        Some((other,)) if !move_it => {
            // Named only to someone who can see it: a spool shared to edit
            // may share its owner's tags with spools that aren't shared.
            let name = spools::get_spool(pool, me, other)
                .await
                .ok()
                .map(|s| spool_name(&s));
            let message = match &name {
                Some(n) => format!("That tag is on {n}."),
                None => "That tag is on another spool.".into(),
            };
            return Err(AppError::Ask {
                code: "tag_on_other_spool",
                message,
                data: serde_json::json!({
                    "spool": name.map(|name| serde_json::json!({ "id": other, "name": name })),
                }),
            });
        }
        _ => {}
    }
    let mut tx = pool.begin().await?;
    put(&mut tx, owner, id, &uid).await?;
    tx.commit().await?;
    spools::get_spool(pool, me, id).await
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
