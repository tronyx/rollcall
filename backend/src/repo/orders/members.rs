//! A shop shared with other logins. Each member works in the owner's shop:
//! its rows keep the owner's id, and the history names the member. One shop
//! per login; a member's own shop data stays, untouched, until they leave.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{MemberRole, NewShopMember, ShopAccess, ShopMember, ShopRole},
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

/// Shares your shop with another login, by their username.
pub async fn add_member(pool: &Db, me: Uuid, input: &NewShopMember) -> AppResult<ShopMember> {
    let name = input.username.trim();
    let them: Option<Uuid> = pool
        .scalar_opt(q("SELECT id FROM users WHERE username = $1").bind(name))
        .await?;
    let them = them.ok_or(AppError::NotFound("account"))?;
    if them == me {
        return Err(AppError::BadRequest("It's your own shop already.".into()));
    }
    let mut tx = pool.begin().await?;
    let elsewhere: i64 = tx
        .scalar(q("SELECT count(*) FROM shop_members WHERE user_id = $1").bind(them))
        .await?;
    if elsewhere > 0 {
        return Err(AppError::BadRequest(format!(
            "{name} already works in a shop. Someone works in one shop at a time."
        )));
    }
    let theirs: i64 = tx
        .scalar(q("SELECT count(*) FROM shop_members WHERE owner_id = $1").bind(them))
        .await?;
    if theirs > 0 {
        return Err(AppError::BadRequest(format!(
            "{name} shares their own shop. They take its members out first."
        )));
    }
    let role = match input.role {
        MemberRole::Staff => ShopRole::Staff,
        MemberRole::Viewer => ShopRole::Viewer,
    };
    tx.run(
        q("INSERT INTO shop_members (user_id, owner_id, role, created_at) VALUES ($1, $2, $3, $4)")
            .bind(them)
            .bind(me)
            .bind(role)
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    members(pool, me)
        .await?
        .into_iter()
        .find(|m| m.user_id == them)
        .ok_or(AppError::NotFound("account"))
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
