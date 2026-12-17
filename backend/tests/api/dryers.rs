//! Filament dryers, each with its slots.

use super::*;
use rollcall::db::{now, q};
use uuid::Uuid;

/// Before dryers had their own list, a drying session's dryer was an
/// equipment item. The migration moves each one used that way into
/// `dryers`, with a slot for each spool drying in it, and leaves the rest.
#[tokio::test]
async fn migration_moves_used_equipment_dryers() {
    let pool = empty_db().await;
    // Every migration before the one that adds dryers. On PostgreSQL this
    // needs `uuidv7()`, which version 18 has.
    let before = match &pool {
        Db::Pg(p) => sqlx::migrate!("./migrations/postgres").run_to(86, p).await,
        Db::Sqlite(p) => sqlx::migrate!("./migrations/sqlite").run_to(75, p).await,
        Db::MySql(p) => sqlx::migrate!("./migrations/mysql").run_to(77, p).await,
    };
    before.unwrap();

    let me = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at) \
             VALUES ($1, 'alice', 'x', true, $2, $2)",
        )
        .bind(me)
        .bind(now()),
    )
    .await
    .unwrap();
    let brand = Uuid::new_v4();
    pool.run(
        q("INSERT INTO brands (id, name, created_at, updated_at) VALUES ($1, 'Acme', $2, $2)")
            .bind(brand)
            .bind(now()),
    )
    .await
    .unwrap();
    let filament = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO filaments (id, owner_id, brand_id, material_id, color_name) \
             SELECT $1, $2, $3, id, 'Black' FROM materials WHERE code = 'PLA'",
        )
        .bind(filament)
        .bind(me)
        .bind(brand),
    )
    .await
    .unwrap();
    let mut equipment = Vec::new();
    for name in ["Sunlu S4", "Spare nozzle"] {
        let id = Uuid::new_v4();
        pool.run(
            q(
                "INSERT INTO equipment (id, owner_id, category, name, created_at, updated_at) \
                 VALUES ($1, $2, 'equipment', $3, $4, $4)",
            )
            .bind(id)
            .bind(me)
            .bind(name)
            .bind(now()),
        )
        .await
        .unwrap();
        equipment.push(id);
    }
    let (dryer, nozzle) = (equipment[0], equipment[1]);

    // Two spools drying in it now, and one that dried there before.
    let start = now() - chrono::Duration::hours(3);
    let mut sessions = Vec::new();
    for (i, ended) in [false, false, true].into_iter().enumerate() {
        let spool = Uuid::new_v4();
        pool.run(
            q("INSERT INTO spools \
               (id, owner_id, filament_id, status, initial_weight_g, remaining_weight_g) \
               VALUES ($1, $2, $3, $4, 1000, 1000)")
            .bind(spool)
            .bind(me)
            .bind(filament)
            .bind(if ended { "active" } else { "drying" }),
        )
        .await
        .unwrap();
        let id = Uuid::new_v4();
        // The finished one started first; the second running one started
        // before the first, so it gets slot 1.
        let started = start + chrono::Duration::minutes([20, 10, 0][i]);
        pool.run(
            q("INSERT INTO drying_sessions \
               (id, spool_id, batch_id, dryer_id, started_at, ended_at, ended_by, created_at) \
               VALUES ($1, $2, $3, $4, $5, $6, $7, $5)")
            .bind(id)
            .bind(spool)
            .bind(Uuid::new_v4())
            .bind(dryer)
            .bind(started)
            .bind(ended.then(|| started + chrono::Duration::hours(1)))
            .bind(ended.then_some("hand")),
        )
        .await
        .unwrap();
        sessions.push(id);
    }

    rollcall::db::migrate(&pool).await.unwrap();

    let dryers: Vec<(Uuid, Uuid, String, i32)> = pool
        .all(q("SELECT id, owner_id, name, slots FROM dryers"))
        .await
        .unwrap();
    assert_eq!(dryers, [(dryer, me, "Sunlu S4".to_string(), 2)]);
    for (id, slot) in sessions.iter().zip([Some(2), Some(1), None]) {
        let (got_dryer, got_slot, name): (Option<Uuid>, Option<i32>, Option<String>) = pool
            .one(
                q("SELECT dryer_id, slot, dryer_name FROM drying_sessions WHERE id = $1").bind(*id),
            )
            .await
            .unwrap();
        assert_eq!(got_dryer, Some(dryer));
        assert_eq!(got_slot, slot, "session {id}");
        assert_eq!(name.as_deref(), Some("Sunlu S4"));
    }
    let left: Vec<Uuid> = pool.column(q("SELECT id FROM equipment")).await.unwrap();
    assert_eq!(
        left,
        [nozzle],
        "the dryer left equipment, the nozzle stayed"
    );
}
