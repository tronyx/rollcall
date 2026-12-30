//! A shop shared with other logins. Each member works in the owner's shop:
//! its rows keep the owner's id, and the history names the member. One shop
//! per login; a member's own shop data stays, untouched, until they leave.
//! Nobody is in a shop until they accept its invite, and a member can always
//! leave.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{
        MemberRole, NewShopMember, ShopAccess, ShopInvitation, ShopInvite, ShopMember, ShopRole,
    },
};
use uuid::Uuid;

/// The shop this login works in: the one they were added to, else their own.
pub async fn shop_of(pool: &Db, user: Uuid) -> AppResult<ShopAccess> {
    #[derive(sqlx::FromRow)]
    struct In {
        owner_id: Uuid,
        owner_name: String,
        role: ShopRole,
    }
    let member: Option<In> = pool
        .opt(
            q(
                "SELECT m.owner_id, u.username AS owner_name, m.role FROM shop_members m \
               JOIN users u ON u.id = m.owner_id WHERE m.user_id = $1",
            )
            .bind(user),
        )
        .await?;
    if let Some(m) = member {
        return Ok(ShopAccess {
            owner_id: m.owner_id,
            owner_name: m.owner_name,
            role: m.role,
        });
    }
    let name: String = pool
        .scalar(q("SELECT username FROM users WHERE id = $1").bind(user))
        .await?;
    Ok(ShopAccess {
        owner_id: user,
        owner_name: name,
        role: ShopRole::Owner,
    })
}

/// Everyone who works in the shop this login works in: its owner and its
/// members, this login too.
pub async fn shop_people(pool: &Db, user: Uuid) -> AppResult<Vec<Uuid>> {
    let owner = shop_of(pool, user).await?.owner_id;
    let mut people: Vec<Uuid> = pool
        .column(q("SELECT user_id FROM shop_members WHERE owner_id = $1").bind(owner))
        .await?;
    people.push(owner);
    Ok(people)
}

/// Who your shop is shared with, in the order they were added.
pub async fn members(pool: &Db, me: Uuid) -> AppResult<Vec<ShopMember>> {
    Ok(pool
        .all(
            q(
                "SELECT m.user_id, u.username, m.role, m.created_at FROM shop_members m \
               JOIN users u ON u.id = m.user_id WHERE m.owner_id = $1 \
               ORDER BY m.created_at, u.username",
            )
            .bind(me),
        )
        .await?)
}

/// How long an invite waits for its answer.
pub const INVITE_DAYS: i64 = 14;

/// Invites sent before this have run out.
fn invites_since() -> chrono::DateTime<chrono::Utc> {
    now() - chrono::Duration::days(INVITE_DAYS)
}

fn expires(at: chrono::DateTime<chrono::Utc>) -> chrono::DateTime<chrono::Utc> {
    at + chrono::Duration::days(INVITE_DAYS)
}

/// Forgets the invites that ran out.
async fn drop_old_invites(pool: &Db) -> AppResult<()> {
    pool.run(q("DELETE FROM shop_invites WHERE created_at <= $1").bind(invites_since()))
        .await?;
    Ok(())
}

/// The invites your shop sent that wait for an answer, oldest first.
pub async fn invites(pool: &Db, me: Uuid) -> AppResult<Vec<ShopInvite>> {
    drop_old_invites(pool).await?;
    let mut all: Vec<ShopInvite> = pool
        .all(
            q(
                "SELECT i.user_id, u.username, i.role, i.created_at FROM shop_invites i \
               JOIN users u ON u.id = i.user_id WHERE i.owner_id = $1 \
               ORDER BY i.created_at, u.username",
            )
            .bind(me),
        )
        .await?;
    for i in &mut all {
        i.expires_at = expires(i.created_at);
    }
    Ok(all)
}

/// Invites another login into your shop, by their username. Nothing changes
/// for them until they accept; asking again sends a fresh invite with the
/// new role. Whether they can join (they work in another shop, or share
/// their own) is only checked when they accept, so an invite says nothing
/// about their shops.
pub async fn invite(pool: &Db, me: Uuid, input: &NewShopMember) -> AppResult<ShopInvite> {
    let name = input.username.trim();
    let them: Option<Uuid> = pool
        .scalar_opt(q("SELECT id FROM users WHERE username = $1").bind(name))
        .await?;
    let them = them.ok_or(AppError::NotFound("account"))?;
    if them == me {
        return Err(AppError::BadRequest("It's your own shop already.".into()));
    }
    let role = match input.role {
        MemberRole::Staff => ShopRole::Staff,
        MemberRole::Viewer => ShopRole::Viewer,
    };
    let mut tx = pool.begin_write().await?;
    let here: i64 = tx
        .scalar(
            q("SELECT count(*) FROM shop_members WHERE user_id = $1 AND owner_id = $2")
                .bind(them)
                .bind(me),
        )
        .await?;
    if here > 0 {
        return Err(AppError::BadRequest(format!(
            "{name} works in your shop already."
        )));
    }
    tx.run(
        q("DELETE FROM shop_invites WHERE owner_id = $1 AND user_id = $2")
            .bind(me)
            .bind(them),
    )
    .await?;
    tx.run(
        q("INSERT INTO shop_invites (owner_id, user_id, role, created_at) VALUES ($1, $2, $3, $4)")
            .bind(me)
            .bind(them)
            .bind(role)
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    invites(pool, me)
        .await?
        .into_iter()
        .find(|i| i.user_id == them)
        .ok_or(AppError::NotFound("invite"))
}

/// Takes back an invite your shop sent.
pub async fn cancel_invite(pool: &Db, me: Uuid, user: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM shop_invites WHERE owner_id = $1 AND user_id = $2")
                .bind(me)
                .bind(user),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("invite"));
    }
    Ok(())
}

/// The invites into other shops sent to you, oldest first.
pub async fn invitations(pool: &Db, me: Uuid) -> AppResult<Vec<ShopInvitation>> {
    drop_old_invites(pool).await?;
    let mut all: Vec<ShopInvitation> = pool
        .all(
            q(
                "SELECT i.owner_id, u.username AS owner_name, i.role, i.created_at \
               FROM shop_invites i JOIN users u ON u.id = i.owner_id WHERE i.user_id = $1 \
               ORDER BY i.created_at, u.username",
            )
            .bind(me),
        )
        .await?;
    for i in &mut all {
        i.expires_at = expires(i.created_at);
    }
    Ok(all)
}

/// Says no to an invite into `owner`'s shop.
pub async fn decline(pool: &Db, me: Uuid, owner: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM shop_invites WHERE owner_id = $1 AND user_id = $2")
                .bind(owner)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("invite"));
    }
    Ok(())
}

/// Accepts the invite into `owner`'s shop: from now on you work there.
///
/// Both logins are locked first, in the same order every time, so two
/// answers at once can't each see the other's shop as it was: no login ends
/// up in a shop whose owner works in another, and no two logins end up in
/// each other's.
pub async fn accept(pool: &Db, me: Uuid, owner: Uuid) -> AppResult<ShopAccess> {
    let mut tx = pool.begin_write().await?;
    let (first, second) = if me < owner { (me, owner) } else { (owner, me) };
    for id in [first, second] {
        tx.run(q("UPDATE users SET updated_at = updated_at WHERE id = $1").bind(id))
            .await?;
    }
    let role: Option<ShopRole> = tx
        .scalar_opt(
            q(
                "SELECT role FROM shop_invites WHERE owner_id = $1 AND user_id = $2 \
               AND created_at > $3",
            )
            .bind(owner)
            .bind(me)
            .bind(invites_since()),
        )
        .await?;
    let role = role.ok_or(AppError::NotFound("invite"))?;
    let mine: i64 = tx
        .scalar(q("SELECT count(*) FROM shop_members WHERE user_id = $1").bind(me))
        .await?;
    if mine > 0 {
        return Err(AppError::BadRequest(
            "You work in another shop. Leave it first.".into(),
        ));
    }
    let shared: i64 = tx
        .scalar(q("SELECT count(*) FROM shop_members WHERE owner_id = $1").bind(me))
        .await?;
    if shared > 0 {
        return Err(AppError::BadRequest(
            "Your own shop is shared. Take its members out first.".into(),
        ));
    }
    let theirs: i64 = tx
        .scalar(q("SELECT count(*) FROM shop_members WHERE user_id = $1").bind(owner))
        .await?;
    if theirs > 0 {
        return Err(AppError::BadRequest(
            "They work in another shop now, so they can't share theirs.".into(),
        ));
    }
    tx.run(
        q("INSERT INTO shop_members (user_id, owner_id, role, created_at) VALUES ($1, $2, $3, $4)")
            .bind(me)
            .bind(owner)
            .bind(role)
            .bind(now()),
    )
    .await?;
    tx.run(
        q("DELETE FROM shop_invites WHERE owner_id = $1 AND user_id = $2")
            .bind(owner)
            .bind(me),
    )
    .await?;
    // Working in another shop, you don't share your own: your invites go.
    tx.run(q("DELETE FROM shop_invites WHERE owner_id = $1").bind(me))
        .await?;
    tx.commit().await?;
    shop_of(pool, me).await
}

/// Leaves the shop you were added to: you're back in your own.
pub async fn leave(pool: &Db, me: Uuid) -> AppResult<()> {
    let n = pool
        .run(q("DELETE FROM shop_members WHERE user_id = $1").bind(me))
        .await?;
    if n == 0 {
        return Err(AppError::BadRequest(
            "You work in your own shop, so there's none to leave.".into(),
        ));
    }
    Ok(())
}

/// Takes someone out of your shop: they're back in their own.
pub async fn remove_member(pool: &Db, me: Uuid, user: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM shop_members WHERE owner_id = $1 AND user_id = $2")
                .bind(me)
                .bind(user),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("member"));
    }
    Ok(())
}
