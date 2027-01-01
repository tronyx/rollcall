//! Printer connections and the spool in each printer slot.

use crate::{
    db::{Db, for_update, now, q, upsert},
    error::{AppError, AppResult},
    models::{ConnectionKind, PrinterSlot, SaveConnection, SpoolStatus, trim_opt},
    repo::spools,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// A connection as stored, secret included. Never sent to a browser.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Stored {
    pub printer_id: Uuid,
    pub owner_id: Uuid,
    pub kind: String,
    pub host: String,
    pub serial: Option<String>,
    pub username: Option<String>,
    pub secret: Option<String>,
    pub enabled: bool,
    /// A Bambu Lab printer's key as first seen: the lower-case hex SHA-256
    /// of its certificate's public key. None until a connection learns it.
    pub cert_pin: Option<String>,
    /// Another key the printer's address showed since, which was refused.
    pub cert_seen: Option<String>,
    /// The connector the connection goes through. None: Rollcall connects to
    /// the printer itself.
    #[sqlx(rename = "helper_id")]
    pub connector_id: Option<Uuid>,
    /// The connector it went through was removed, and no save has said since
    /// how the printer is reached now. It is off, and stays off until one
    /// does.
    #[sqlx(rename = "helper_removed")]
    pub connector_removed: bool,
    /// While it has lost its connector: whether it was on when the connector was
    /// removed. False otherwise.
    pub enabled_before_removal: bool,
}

impl Stored {
    pub fn kind(&self) -> Option<ConnectionKind> {
        ConnectionKind::parse(&self.kind)
    }

    pub fn has_secret(&self) -> bool {
        self.secret.as_deref().is_some_and(|s| !s.is_empty())
    }

    /// With the secret as it was typed (it may be stored encrypted).
    fn opened(mut self) -> Self {
        self.secret = crate::secrets::open_opt(self.secret);
        self
    }
}

/// What saving says of a connector that isn't there, or that hasn't been
/// paired: it was removed, perhaps while the form that names it was open.
pub const NO_CONNECTOR: &str =
    "That Rollcall Connector isn't in Rollcall. Choose another one for this printer.";

/// What saving says when it isn't said how the printer is reached.
pub const NO_WAY: &str = "Choose a Rollcall Connector, or none.";

/// What saving says of a printer whose connector was removed, when the save
/// turns it on without saying how it is reached now.
pub const CHOOSE_A_WAY: &str = "This printer's Rollcall Connector was removed. Choose how \
                                Rollcall reaches it before you turn it on: through a Rollcall \
                                Connector, or directly.";

/// What saving says when it names a connector and says `direct` too.
pub const BOTH_WAYS: &str = "Choose a Rollcall Connector or a direct connection, not both.";

/// The way a save names, when it names one properly: `Some(connector)`
/// through that connector, `None` from Rollcall itself. Refused when the save
/// doesn't say ([`NO_WAY`]), or says both ([`BOTH_WAYS`]).
pub fn way(input: &SaveConnection) -> AppResult<Option<Uuid>> {
    let Some(connector_id) = input.connector_id else {
        return Err(AppError::BadRequest(NO_WAY.into()));
    };
    if connector_id.is_some() && input.direct {
        return Err(AppError::BadRequest(BOTH_WAYS.into()));
    }
    Ok(connector_id)
}

const COLUMNS: &str = "c.printer_id, p.owner_id, c.kind, c.host, c.serial, c.username, \
                       c.secret, c.enabled, c.cert_pin, c.cert_seen, c.helper_id, \
                       c.helper_removed, c.enabled_before_removal";

pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Stored>> {
    let rows: Vec<Stored> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM printer_connections c \
                 JOIN printers p ON p.id = c.printer_id WHERE p.owner_id = $1"
            ))
            .bind(me),
        )
        .await?;
    Ok(rows.into_iter().map(Stored::opened).collect())
}

pub async fn get(pool: &Db, printer_id: Uuid) -> AppResult<Option<Stored>> {
    let row: Option<Stored> = pool
        .opt(
            q(format!(
                "SELECT {COLUMNS} FROM printer_connections c \
                 JOIN printers p ON p.id = c.printer_id WHERE c.printer_id = $1"
            ))
            .bind(printer_id),
        )
        .await?;
    Ok(row.map(Stored::opened))
}

/// Every connection that's turned on, for starting them all.
pub async fn enabled(pool: &Db) -> AppResult<Vec<Stored>> {
    let rows: Vec<Stored> = pool
        .all(q(format!(
            "SELECT {COLUMNS} FROM printer_connections c \
             JOIN printers p ON p.id = c.printer_id WHERE c.enabled"
        )))
        .await?;
    Ok(rows.into_iter().map(Stored::opened).collect())
}

/// A 404 unless there is such a printer, whoever's it is.
pub async fn a_printer(pool: &Db, printer_id: Uuid) -> AppResult<()> {
    let ok: bool = pool
        .scalar(q("SELECT EXISTS (SELECT 1 FROM printers WHERE id = $1)").bind(printer_id))
        .await?;
    if ok {
        Ok(())
    } else {
        Err(AppError::NotFound("printer"))
    }
}

/// A 404, as for a printer there isn't, unless `printer_id` is `me`'s.
pub async fn own_printer(pool: &Db, me: Uuid, printer_id: Uuid) -> AppResult<()> {
    let ok: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM printers WHERE id = $1 AND owner_id = $2)")
                .bind(printer_id)
                .bind(me),
        )
        .await?;
    if ok {
        Ok(())
    } else {
        Err(AppError::NotFound("printer"))
    }
}

/// Saves `me`'s printer's connection. Every save says how the printer is
/// reached: through the connector `input.connector_id` names, or, with `null`,
/// from Rollcall itself. One that doesn't say is refused ([`NO_WAY`]).
/// Nothing is left as it was stored, so a connection that a connector's
/// removal turned off is never turned on again by a save that didn't
/// choose its way anew, and no save takes a connector away without saying
/// so. A connector that isn't there, or isn't paired, is refused
/// ([`NO_CONNECTOR`]) and nothing is saved. The saved secret stays with the
/// printer from one connector to another, as its certificate does. It
/// doesn't cross between a connector and Rollcall itself: see `same_side`.
///
/// A connection that lost its connector (`connector_removed`) names none, like
/// one that never had one, so for it "no connector" is what it was left with
/// and not yet a choice. It is turned on only by a save that names a
/// connector, or that says `direct` with no connector ([`CHOOSE_A_WAY`]). Such
/// a save is the choice, and the connection is one like any other after
/// it. A save that leaves it off may leave the choice for later. Whether
/// it was on when the connector went (`enabled_before_removal`) is kept until
/// the choice, and forgotten with it.
pub async fn save(pool: &Db, me: Uuid, printer_id: Uuid, input: SaveConnection) -> AppResult<()> {
    let connector_id = way(&input)?;
    // Whether this save says how the printer is reached, beyond repeating
    // what a connection without a connector has anyway.
    let chosen = connector_id.is_some() || input.direct;
    own_printer(pool, me, printer_id).await?;
    let host = input.host.trim().to_string();
    if host.is_empty() || host.contains(['/', ' ']) {
        return Err(AppError::BadRequest(
            "the printer's address is its IP address or host name, like 192.168.1.50".into(),
        ));
    }
    let serial = trim_opt(input.serial);
    let username = trim_opt(input.username);
    let secret = trim_opt(input.secret);
    let existing = get(pool, printer_id).await?;
    // A secret belongs to one printer at one address: it doesn't carry over
    // to another kind of printer, and it isn't sent to a new address. Either
    // change needs the secret entered again.
    let same_printer = existing
        .as_ref()
        .is_some_and(|e| e.kind() == Some(input.kind) && e.host.trim().eq_ignore_ascii_case(&host));
    // It was also entered for one side: a connector's network, or Rollcall's
    // own. The same address can be another machine from the other side, so
    // a save that crosses between a connector and Rollcall itself, either
    // way, forgets the secret unless it brings one. Another connector is the
    // same side. A connection that lost its connector names none but was a
    // connector's, and still is, after a save that leaves it off, until a way
    // is chosen: Rollcall connects to none of those itself.
    let was_through_connector = existing
        .as_ref()
        .is_some_and(|e| e.connector_id.is_some() || e.connector_removed);
    let through_connector = connector_id.is_some()
        || (!chosen && existing.as_ref().is_some_and(|e| e.connector_removed));
    let same_side = existing.is_some() && was_through_connector == through_connector;
    let keeps_secret =
        same_printer && same_side && existing.as_ref().is_some_and(Stored::has_secret);
    // The pinned key belongs to one printer too, and that is its serial number
    // as well: another printer at the same address has another key. The serial
    // is compared as written. The statement below asks again of the row as it
    // is when written: a connection may have learned a key for another address
    // since `existing` was read, and that key must not stay with this one. The
    // two key columns are set first there, as MySQL reads columns set earlier
    // in the same statement. The connector is only the way to the printer, not
    // the printer: another connector, or none, keeps the key, so changing the
    // way there is no way to have another key learned. The secret's side is
    // asked again of the row too, before the connector's columns are set. What
    // was remembered of a connection that lost its connector (whether it was
    // on) goes with the choice of a way.
    let keeps_pin = same_printer && existing.as_ref().is_some_and(|e| e.serial == serial);
    // As it is stored: encrypted when `SECRET_KEY` is set.
    let secret = crate::secrets::seal_opt(secret);
    match input.kind {
        ConnectionKind::Bambu => {
            if serial.is_none() {
                return Err(AppError::BadRequest(
                    "a Bambu Lab printer needs its serial number".into(),
                ));
            }
            if secret.is_none() && !keeps_secret {
                return Err(AppError::BadRequest(
                    "a Bambu Lab printer needs its LAN access code".into(),
                ));
            }
        }
        // The API key is optional: Moonraker trusts clients on its list.
        ConnectionKind::Moonraker => {}
        ConnectionKind::PrusaLink => {
            if secret.is_none() && !keeps_secret {
                return Err(AppError::BadRequest(
                    "a Prusa printer needs its PrusaLink password or API key".into(),
                ));
            }
        }
        ConnectionKind::OctoPrint => {
            if secret.is_none() && !keeps_secret {
                return Err(AppError::BadRequest(
                    "OctoPrint needs an API key: make one for Rollcall in OctoPrint's \
                     settings, under Application Keys"
                        .into(),
                ));
            }
        }
    }
    // The connector is looked at and the connection written in one step. The
    // connector's row is held meanwhile, as removing a connector holds it: a
    // removal waits for this save and then turns its connection off, or
    // this save waits for the removal and then finds no connector.
    let mut tx = pool.begin_write().await?;
    if let Some(connector) = connector_id {
        let paired: Option<Uuid> = tx
            .scalar_opt(
                q(format!(
                    "SELECT id FROM helpers WHERE id = $1 AND key_hash IS NOT NULL{}",
                    for_update(tx.backend())
                ))
                .bind(connector),
            )
            .await?;
        if paired.is_none() {
            return Err(AppError::BadRequest(NO_CONNECTOR.into()));
        }
    }
    // Read as the row is written, and held: a connector's removal that came
    // after `existing` was read has either marked the row by now, or waits
    // for this save and marks it then.
    let lost_connector: bool = tx
        .scalar_opt(
            q(format!(
                "SELECT helper_removed FROM printer_connections WHERE printer_id = $1{}",
                for_update(tx.backend())
            ))
            .bind(printer_id),
        )
        .await?
        .unwrap_or(false);
    if lost_connector && !chosen && input.enabled {
        return Err(AppError::BadRequest(CHOOSE_A_WAY.into()));
    }
    if existing.is_some() {
        tx.run(
            q(r#"
            UPDATE printer_connections
            SET cert_pin = CASE WHEN $10 AND kind = $2 AND lower(trim(host)) = lower($3)
                                     AND COALESCE(serial, '') = COALESCE($4, '')
                                THEN cert_pin ELSE NULL END,
                cert_seen = CASE WHEN $10 AND kind = $2 AND lower(trim(host)) = lower($3)
                                      AND COALESCE(serial, '') = COALESCE($4, '')
                                 THEN cert_seen ELSE NULL END,
                kind = $2, host = $3, serial = $4, username = $5,
                secret = CASE WHEN $9 AND (helper_id IS NOT NULL OR helper_removed) = $13
                              THEN COALESCE($6, secret) ELSE $6 END,
                enabled = $7, updated_at = $8, helper_id = $11, helper_removed = $12,
                enabled_before_removal = $12 AND enabled_before_removal
            WHERE printer_id = $1
            "#)
            .bind(printer_id)
            .bind(input.kind.as_str())
            .bind(&host)
            .bind(&serial)
            .bind(&username)
            .bind(&secret)
            .bind(input.enabled)
            .bind(now())
            .bind(same_printer && same_side)
            .bind(keeps_pin)
            .bind(connector_id)
            .bind(lost_connector && !chosen)
            .bind(connector_id.is_some() || (lost_connector && !chosen)),
        )
        .await?;
    } else {
        tx.run(
            q(r#"
            INSERT INTO printer_connections
                (printer_id, kind, host, serial, username, secret, enabled, job_logged, updated_at,
                 helper_id)
            VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8, $9)
            "#)
            .bind(printer_id)
            .bind(input.kind.as_str())
            .bind(&host)
            .bind(&serial)
            .bind(&username)
            .bind(&secret)
            .bind(input.enabled)
            .bind(now())
            .bind(connector_id),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The key the printer's connections are held to, once one has learned it.
pub async fn cert_pin(pool: &Db, printer_id: Uuid) -> AppResult<Option<String>> {
    let pin: Option<Option<String>> = pool
        .scalar_opt(
            q("SELECT cert_pin FROM printer_connections WHERE printer_id = $1").bind(printer_id),
        )
        .await?;
    Ok(pin.flatten())
}

/// Keeps the key a printer showed on its first connection. Only the first:
/// a pin that is there is never written over, and nothing is kept for an
/// address or a serial number the connection has since changed from: at the
/// same address, another serial number is another printer, with another key.
/// True when it was kept.
pub async fn learn_pin(
    pool: &Db,
    printer_id: Uuid,
    host: &str,
    serial: &str,
    pin: &str,
) -> AppResult<bool> {
    let changed = pool
        .run(
            q(r#"
            UPDATE printer_connections SET cert_pin = $3, cert_seen = NULL
            WHERE printer_id = $1 AND host = $2 AND kind = 'bambu' AND cert_pin IS NULL
              AND COALESCE(serial, '') = $4
            "#)
            .bind(printer_id)
            .bind(host)
            .bind(pin)
            .bind(serial),
        )
        .await?;
    Ok(changed > 0)
}

/// Notes a key that was refused because it isn't the pin, for the printer's
/// owner to look at. A connection that is refused tries again and again, so
/// this writes only when the key isn't the one already noted. True when it
/// wrote.
pub async fn note_refused(pool: &Db, printer_id: Uuid, host: &str, seen: &str) -> AppResult<bool> {
    let changed = pool
        .run(
            q(r#"
            UPDATE printer_connections SET cert_seen = $3
            WHERE printer_id = $1 AND host = $2 AND kind = 'bambu'
              AND cert_pin IS NOT NULL AND cert_pin <> $3
              AND (cert_seen IS NULL OR cert_seen <> $3)
            "#)
            .bind(printer_id)
            .bind(host)
            .bind(seen),
        )
        .await?;
    Ok(changed > 0)
}

/// Forgets the refused key: a connection has opened under the pin, so the
/// printer at this address is the one known again, and the other key isn't
/// left for its owner to trust later.
pub async fn clear_seen(pool: &Db, printer_id: Uuid, host: &str) -> AppResult<()> {
    pool.run(
        q(r#"
        UPDATE printer_connections SET cert_seen = NULL
        WHERE printer_id = $1 AND host = $2 AND cert_seen IS NOT NULL
        "#)
        .bind(printer_id)
        .bind(host),
    )
    .await?;
    Ok(())
}

/// Makes the refused key the pin, if `seen` is still the key on record: the
/// printer may have shown yet another one since its owner looked. True when
/// the pin changed.
pub async fn trust_seen(pool: &Db, printer_id: Uuid, seen: &str) -> AppResult<bool> {
    // `cert_pin` is set first, as MySQL reads columns set earlier in the
    // same statement.
    let changed = pool
        .run(
            q(r#"
            UPDATE printer_connections SET cert_pin = cert_seen, cert_seen = NULL
            WHERE printer_id = $1 AND kind = 'bambu' AND cert_seen = $2
            "#)
            .bind(printer_id)
            .bind(seen),
        )
        .await?;
    Ok(changed > 0)
}

pub async fn delete(pool: &Db, me: Uuid, printer_id: Uuid) -> AppResult<()> {
    own_printer(pool, me, printer_id).await?;
    pool.run(q("DELETE FROM printer_connections WHERE printer_id = $1").bind(printer_id))
        .await?;
    Ok(())
}

/// The print the printer last started, and whether it's logged.
pub async fn job(pool: &Db, printer_id: Uuid) -> AppResult<(Option<String>, bool)> {
    Ok(pool
        .opt(
            q("SELECT job_key, job_logged FROM printer_connections WHERE printer_id = $1")
                .bind(printer_id),
        )
        .await?
        .unwrap_or((None, false)))
}

pub async fn set_job(pool: &Db, printer_id: Uuid, key: &str, logged: bool) -> AppResult<()> {
    // A new job starts its clock; the same one keeps it. `job_started_at` is
    // set first, as MySQL reads columns set earlier in the same statement.
    pool.run(
        q(r#"
        UPDATE printer_connections
        SET job_started_at = CASE WHEN job_key = $2 THEN job_started_at ELSE $4 END,
            job_trays = CASE WHEN job_key = $2 THEN job_trays ELSE NULL END,
            job_stops = CASE WHEN job_key = $2 THEN job_stops ELSE NULL END,
            job_key = $2, job_logged = $3
        WHERE printer_id = $1
        "#)
        .bind(printer_id)
        .bind(key)
        .bind(logged)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// A job the printer started: like `set_job` with `logged` false, except
/// that the same job started again after it was logged (printed again from
/// the printer) is a new run, with its own clock and trays.
pub async fn start_job(pool: &Db, printer_id: Uuid, key: &str) -> AppResult<()> {
    pool.run(
        q(r#"
        UPDATE printer_connections
        SET job_started_at = CASE WHEN job_key = $2 AND NOT job_logged THEN job_started_at ELSE $3 END,
            job_trays = CASE WHEN job_key = $2 AND NOT job_logged THEN job_trays ELSE NULL END,
            job_stops = CASE WHEN job_key = $2 AND NOT job_logged THEN job_stops ELSE NULL END,
            job_key = $2, job_logged = false
        WHERE printer_id = $1
        "#)
        .bind(printer_id)
        .bind(key)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// Keeps what the printer's trays held when its job started (JSON), the
/// first time it's given for that job: a later look, as after a restart
/// in the middle of the print, doesn't replace it.
pub async fn set_job_trays(pool: &Db, printer_id: Uuid, key: &str, trays: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE printer_connections SET job_trays = $3 \
           WHERE printer_id = $1 AND job_key = $2 AND job_trays IS NULL")
        .bind(printer_id)
        .bind(key)
        .bind(trays),
    )
    .await?;
    Ok(())
}

/// What the printer's trays held when the job started, if that was kept.
pub async fn job_trays(pool: &Db, printer_id: Uuid, key: &str) -> AppResult<Option<String>> {
    Ok(pool
        .scalar_opt(
            q("SELECT job_trays FROM printer_connections WHERE printer_id = $1 AND job_key = $2")
                .bind(printer_id)
                .bind(key),
        )
        .await?
        .flatten())
}

/// Keeps where the printer's job paused or changed trays (JSON), over what
/// was kept before. Only for the job it is on, while that isn't logged.
pub async fn set_job_stops(pool: &Db, printer_id: Uuid, key: &str, stops: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE printer_connections SET job_stops = $3 \
           WHERE printer_id = $1 AND job_key = $2 AND NOT job_logged")
        .bind(printer_id)
        .bind(key)
        .bind(stops),
    )
    .await?;
    Ok(())
}

/// Where the printer's job paused or changed trays, if that was kept and
/// the job isn't logged yet.
pub async fn job_stops(pool: &Db, printer_id: Uuid, key: &str) -> AppResult<Option<String>> {
    Ok(pool
        .scalar_opt(
            q("SELECT job_stops FROM printer_connections \
               WHERE printer_id = $1 AND job_key = $2 AND NOT job_logged")
            .bind(printer_id)
            .bind(key),
        )
        .await?
        .flatten())
}

/// Those of `spools` that are still there and that the account can change.
pub async fn editable_spools(
    pool: &Db,
    me: Uuid,
    spools: impl IntoIterator<Item = Uuid>,
) -> AppResult<HashSet<Uuid>> {
    let mut out = HashSet::new();
    for id in spools {
        let ok: bool = pool
            .scalar(
                q(format!(
                    "SELECT EXISTS (SELECT 1 FROM spools s WHERE s.id = $1 AND {})",
                    super::spool_editable("s.owner_id", "s.location_id", "$2")
                ))
                .bind(id)
                .bind(me),
            )
            .await?;
        if ok {
            out.insert(id);
        }
    }
    Ok(out)
}

/// How long the printer's current job has run, when Rollcall saw it start.
/// None past a week, as that's a clock that missed the job's end.
pub async fn job_seconds(pool: &Db, printer_id: Uuid) -> AppResult<Option<i64>> {
    let started: Option<chrono::DateTime<chrono::Utc>> = pool
        .scalar_opt(
            q("SELECT job_started_at FROM printer_connections WHERE printer_id = $1")
                .bind(printer_id),
        )
        .await?
        .flatten();
    Ok(started
        .map(|t| (now() - t).num_seconds())
        .filter(|s| (0..7 * 24 * 3600).contains(s)))
}

pub async fn slots(pool: &Db, printer_id: Uuid) -> AppResult<Vec<PrinterSlot>> {
    Ok(pool
        .all(
            q("SELECT slot, spool_id FROM printer_slots WHERE printer_id = $1 ORDER BY slot")
                .bind(printer_id),
        )
        .await?)
}

/// A printer slot's spool and what its filament is made of.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SlotFilament {
    pub slot: i16,
    pub spool_id: Uuid,
    #[sqlx(try_from = "crate::db::Dec")]
    pub diameter_mm: rust_decimal::Decimal,
    /// The filament's own density, else its material's.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub density_g_cm3: Option<rust_decimal::Decimal>,
}

/// The filament on each of a printer's slots, for turning a length or a
/// volume of it into grams.
pub async fn slot_filaments(pool: &Db, printer_id: Uuid) -> AppResult<Vec<SlotFilament>> {
    Ok(pool
        .all(
            q(r#"
            SELECT ps.slot, ps.spool_id, f.diameter_mm,
                   COALESCE(f.density_g_cm3, m.density_g_cm3) AS density_g_cm3
            FROM printer_slots ps
            JOIN spools s    ON s.id = ps.spool_id
            JOIN filaments f ON f.id = s.filament_id
            JOIN materials m ON m.id = f.material_id
            WHERE ps.printer_id = $1 ORDER BY ps.slot
            "#)
            .bind(printer_id),
        )
        .await?)
}

/// The spools in the slots of all your printers, by printer, in one read.
pub async fn all_slots(pool: &Db, me: Uuid) -> AppResult<HashMap<Uuid, Vec<PrinterSlot>>> {
    let rows: Vec<(Uuid, i16, Uuid)> = pool
        .all(
            q(r#"
            SELECT ps.printer_id, ps.slot, ps.spool_id FROM printer_slots ps
            JOIN printers p ON p.id = ps.printer_id
            WHERE p.owner_id = $1 ORDER BY ps.printer_id, ps.slot
            "#)
            .bind(me),
        )
        .await?;
    let mut out: HashMap<Uuid, Vec<PrinterSlot>> = HashMap::new();
    for (printer_id, slot, spool_id) in rows {
        out.entry(printer_id)
            .or_default()
            .push(PrinterSlot { slot, spool_id });
    }
    Ok(out)
}

/// The spool each of these RFID tags is linked to, among the ones `owner`
/// may change: their own first, then the one changed last. One read for
/// all the tags a printer reports. The keys are lowercase, since MySQL
/// compares tags without regard to case.
async fn tagged_spools(
    pool: &Db,
    owner: Uuid,
    tags: &[(i16, String)],
) -> AppResult<HashMap<String, Uuid>> {
    if tags.is_empty() {
        return Ok(HashMap::new());
    }
    let marks: Vec<String> = (0..tags.len()).map(|i| format!("${}", i + 2)).collect();
    let mut query = q(format!(
        "SELECT s.printer_tag, s.id FROM spools s \
         WHERE s.printer_tag IN ({}) AND {} \
         ORDER BY (s.owner_id = $1) DESC, s.updated_at DESC",
        marks.join(", "),
        super::spool_editable("s.owner_id", "s.location_id", "$1")
    ))
    .bind(owner);
    for (_, tag) in tags {
        query = query.bind(tag);
    }
    let rows: Vec<(String, Uuid)> = pool.all(query).await?;
    let mut out = HashMap::new();
    for (tag, spool) in rows {
        out.entry(tag.to_lowercase()).or_insert(spool);
    }
    Ok(out)
}

/// Puts a spool in one of the printer's slots, or empties it, by hand. An
/// entry of several spools can sit in as many slots as it has spools, on any
/// of your printers. A single spool moves: it leaves the slot it was in.
pub async fn set_slot(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    slot: i16,
    spool_id: Option<Uuid>,
) -> AppResult<Vec<PrinterSlot>> {
    place(pool, me, printer_id, slot, spool_id, false).await
}

/// Puts a spool in a slot because its RFID tag was read there. The tag is on
/// one spool, so it leaves any other slot.
async fn place_tagged(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    slot: i16,
    spool_id: Option<Uuid>,
) -> AppResult<Vec<PrinterSlot>> {
    place(pool, me, printer_id, slot, spool_id, true).await
}

async fn place(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    slot: i16,
    spool_id: Option<Uuid>,
    moved: bool,
) -> AppResult<Vec<PrinterSlot>> {
    own_printer(pool, me, printer_id).await?;
    if !(0..=255).contains(&slot) {
        return Err(AppError::BadRequest("no such slot".into()));
    }
    let mut tx = pool.begin_write().await?;
    let was: Option<Uuid> = tx
        .scalar_opt(
            q("SELECT spool_id FROM printer_slots WHERE printer_id = $1 AND slot = $2")
                .bind(printer_id)
                .bind(slot),
        )
        .await?;
    // The spools first, then the slot: the order every transaction that
    // changes both takes its locks in (see `spools::lock`).
    let mut both: Vec<Uuid> = was.into_iter().chain(spool_id).collect();
    both.sort();
    both.dedup();
    for id in both {
        spools::lock(&mut tx, id).await?;
    }
    tx.run(
        q("DELETE FROM printer_slots WHERE printer_id = $1 AND slot = $2")
            .bind(printer_id)
            .bind(slot),
    )
    .await?;
    if let Some(mut spool_id) = spool_id {
        let ok: bool = tx
            .scalar(
                q(format!(
                    "SELECT EXISTS (SELECT 1 FROM spools s WHERE s.id = $1 AND {} IN ('owner', 'edit'))",
                    super::spool_access("s.owner_id", "s.location_id", "$2")
                ))
                .bind(spool_id)
                .bind(me),
            )
            .await?;
        if !ok {
            return Err(AppError::NotFound("spool"));
        }
        let mut count: i32 = tx
            .scalar(q("SELECT spool_count FROM spools WHERE id = $1").bind(spool_id))
            .await?;
        // Putting an entry of several spools in a slot takes one of them
        // out into its own entry, in use: the one in use when it isn't in a
        // printer yet, else a sealed one. A slot holds one spool, and the
        // rest stay on the shelf. One placed by its RFID tag takes the tag
        // along, since the tag is on the spool in the slot.
        if count > 1 && was != Some(spool_id) {
            let in_a_slot: bool = tx
                .scalar(
                    q("SELECT EXISTS (SELECT 1 FROM printer_slots WHERE spool_id = $1)")
                        .bind(spool_id),
                )
                .await?;
            let take = if in_a_slot {
                spools::Take::Unopened
            } else {
                spools::Take::InUse
            };
            if let Some(new) =
                spools::split_off(&mut tx, spool_id, take, Some(SpoolStatus::Active)).await?
            {
                if moved {
                    move_tag(&mut tx, spool_id, new).await?;
                }
                spool_id = new;
                count = 1;
            }
        }
        // The other slots of your printers it's in.
        let elsewhere: Vec<String> = tx
            .column(
                q(
                    "SELECT p.name FROM printer_slots ps JOIN printers p ON p.id = ps.printer_id \
                   WHERE ps.spool_id = $1 AND p.owner_id = $2 ORDER BY p.name",
                )
                .bind(spool_id)
                .bind(me),
            )
            .await?;
        if moved || count <= 1 {
            tx.run(
                q(
                    "DELETE FROM printer_slots WHERE spool_id = $1 AND printer_id IN \
                   (SELECT id FROM printers WHERE owner_id = $2)",
                )
                .bind(spool_id)
                .bind(me),
            )
            .await?;
        } else if elsewhere.len() >= count as usize {
            let mut names = elsewhere;
            names.dedup();
            return Err(AppError::Conflict(format!(
                "All {count} spools of this are already in a slot ({}). Take one out first, \
                 or raise the spool count.",
                names.join(", ")
            )));
        }
        let sql = upsert(
            pool.backend(),
            "INSERT INTO printer_slots (printer_id, slot, spool_id) VALUES ($1, $2, $3)",
            "printer_id, slot",
            &["spool_id"],
        );
        tx.run(q(sql).bind(printer_id).bind(slot).bind(spool_id))
            .await?;
    }
    tx.commit().await?;
    slots(pool, printer_id).await
}

/// Moves a spool's RFID tag to the spool just taken out of its entry.
async fn move_tag(tx: &mut crate::db::Tx, from: Uuid, to: Uuid) -> AppResult<()> {
    let tag: Option<String> = tx
        .scalar_opt::<Option<String>>(q("SELECT printer_tag FROM spools WHERE id = $1").bind(from))
        .await?
        .flatten();
    if let Some(tag) = tag {
        tx.run(q("UPDATE spools SET printer_tag = NULL WHERE id = $1").bind(from))
            .await?;
        tx.run(
            q("UPDATE spools SET printer_tag = $2 WHERE id = $1")
                .bind(to)
                .bind(tag),
        )
        .await?;
    }
    Ok(())
}

/// What a slot held, as last matched: the tag the printer read and the
/// spool picked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSeen {
    pub tag: String,
    pub spool_id: Option<Uuid>,
    /// Someone emptied the slot by hand while this tag stayed in it.
    pub emptied: bool,
}

/// Matches the RFID tags a printer reads to spools. A tag linked to a spool
/// puts that spool in its slot. A spool picked for a slot whose tag isn't
/// linked yet gets linked, and picking another spool while the same tag
/// stays in the slot moves the link to it. A tag is on one spool at a time.
/// Returns what each tagged slot holds now, and whether anything changed.
pub async fn match_tags(
    pool: &Db,
    owner: Uuid,
    printer_id: Uuid,
    tags: &[(i16, String)],
    before: &BTreeMap<i16, TagSeen>,
) -> AppResult<(BTreeMap<i16, TagSeen>, bool)> {
    let mut changed = false;
    let mut cleared = BTreeMap::new();
    let mut current = slots(pool, printer_id).await?;
    let mut tagged = tagged_spools(pool, owner, tags).await?;
    for (slot, tag) in tags {
        let picked = current.iter().find(|s| s.slot == *slot).map(|s| s.spool_id);
        let prev = before.get(slot).filter(|p| p.tag == *tag);
        // The same spool still in the slot, but someone picked another.
        let repicked = prev.is_some_and(|p| p.spool_id != picked) && picked.is_some();
        // Someone emptied the slot by hand: leave it until the spool changes.
        if let Some(p) = prev.filter(|p| p.spool_id.is_some() && picked.is_none()) {
            // Said when it happens, not on every report after.
            if !p.emptied {
                tracing::debug!(
                    "printer {printer_id}: slot {slot}: emptied by hand; tag {tag} left alone until the spool changes"
                );
            }
            cleared.insert(*slot, p.spool_id);
            continue;
        }
        let linked: Option<Uuid> = if repicked {
            None
        } else {
            tagged.get(&tag.to_lowercase()).copied()
        };
        match (linked, picked) {
            (Some(spool), p) if p != Some(spool) => {
                tracing::debug!(
                    "printer {printer_id}: slot {slot}: tag {tag} is spool {spool}; putting it in the slot"
                );
                current = place_tagged(pool, owner, printer_id, *slot, Some(spool)).await?;
                changed = true;
            }
            (None, Some(spool)) => {
                let has: Option<String> = pool
                    .scalar(q("SELECT printer_tag FROM spools WHERE id = $1").bind(spool))
                    .await?;
                if repicked || has.is_none() {
                    tracing::debug!(
                        "printer {printer_id}: slot {slot}: linking tag {tag} to spool {spool}, picked for the slot"
                    );
                    link_tag(pool, owner, spool, tag).await?;
                    // The links changed: read them again for the slots left.
                    tagged = tagged_spools(pool, owner, tags).await?;
                } else {
                    // The picked spool has its own tag, so another spool
                    // was loaded: the slot needs picking again.
                    tracing::debug!(
                        "printer {printer_id}: slot {slot}: tag {tag} isn't spool {spool}'s; emptying the slot to be picked again"
                    );
                    current = set_slot(pool, owner, printer_id, *slot, None).await?;
                }
                changed = true;
            }
            _ => {}
        }
    }
    let seen = tags
        .iter()
        .map(|(slot, tag)| {
            let spool_id = match cleared.get(slot) {
                Some(was) => *was,
                None => current.iter().find(|s| s.slot == *slot).map(|s| s.spool_id),
            };
            (
                *slot,
                TagSeen {
                    tag: tag.clone(),
                    spool_id,
                    emptied: cleared.contains_key(slot),
                },
            )
        })
        .collect();
    Ok((seen, changed))
}

/// Links a printer's RFID tag to a spool, taking it off any other.
async fn link_tag(pool: &Db, owner: Uuid, spool_id: Uuid, tag: &str) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    tx.run(
        q("UPDATE spools SET printer_tag = NULL WHERE owner_id = $1 AND printer_tag = $2 AND id <> $3")
            .bind(owner)
            .bind(tag)
            .bind(spool_id),
    )
    .await?;
    tx.run(
        q("UPDATE spools SET printer_tag = $1 WHERE id = $2")
            .bind(tag)
            .bind(spool_id),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
