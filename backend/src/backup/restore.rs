//! Restoring a backup: unlocking and reading it, checking it in full, then
//! putting the rows and files back.

use super::{
    BUSY, DATA_FILE, Data, FORMAT, Restored, TABLES, Table, VERSION, crypt, from_json,
    photo_name_ok, saved_password, usable_secrets, write_secrets,
};
use crate::{
    db::{Arg, Backend, Db, Kind, Tx, q},
    error::{AppError, AppResult},
};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::Path,
};

/// Replaces everything in the database, and the photos, with the backup at
/// `path`. Everyone is signed out. The backup is checked in full first, and
/// the rows go in as one transaction, so a bad file changes nothing.
pub async fn restore(db: &Db, uploads: &Path, path: &Path) -> AppResult<Restored> {
    restore_with(db, uploads, path, false).await
}

/// `restore`. A backup made with `SECRET_KEY` set holds the saved secrets
/// encrypted: with a different key here (or none) the restore is refused
/// before anything changes, unless `without_secrets`, which restores the
/// rest and leaves the secrets to be entered again.
pub async fn restore_with(
    db: &Db,
    uploads: &Path,
    path: &Path,
    without_secrets: bool,
) -> AppResult<Restored> {
    restore_opts(
        db,
        uploads,
        path,
        &RestoreOptions {
            without_secrets,
            password: None,
        },
    )
    .await
}

/// How to restore: see [`restore_with`]. `password` opens a protected
/// backup; without one, the saved backup password is tried.
#[derive(Default)]
pub struct RestoreOptions {
    pub without_secrets: bool,
    pub password: Option<String>,
}

/// The way into a backup file: nothing for a plain one, the key for a
/// protected one, with the password that gave it.
#[derive(Clone)]
pub(crate) struct Unlocked {
    key: Option<crypt::Key>,
    password: Option<String>,
}

/// The error a protected backup that didn't open is refused with: a 409
/// the page answers by asking for the password (`wrong` when one was
/// given and isn't it).
fn locked(e: crypt::Locked) -> AppError {
    match e {
        crypt::Locked::Damaged(_) => AppError::BadRequest(e.to_string()),
        _ => AppError::Ask {
            code: "backup_password",
            message: e.to_string(),
            data: serde_json::json!({ "wrong": e == crypt::Locked::WrongPassword }),
        },
    }
}

/// Opens the way into the backup at `path`: with `password` if one is
/// given, else with the saved backup password. A protected backup neither
/// opens is refused, asking for its password.
pub(crate) async fn unlock(db: &Db, path: &Path, password: Option<&str>) -> AppResult<Unlocked> {
    let given = password.filter(|p| !p.is_empty()).map(str::to_string);
    // A saved password this server can't read is as good as none here.
    let saved = match &given {
        Some(_) => None,
        None => saved_password(db).await.ok().flatten(),
    };
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        if !crypt::is_protected(&path).map_err(anyhow::Error::from)? {
            return Ok(Unlocked {
                key: None,
                password: None,
            });
        }
        let was_given = given.is_some();
        let Some(password) = given.or(saved) else {
            return Err(locked(crypt::Locked::NeedsPassword));
        };
        match crypt::unlock(&path, &password) {
            Ok(key) => Ok(Unlocked {
                key: Some(key),
                password: Some(password),
            }),
            // The saved password not fitting isn't a wrong answer of
            // the person's: they haven't been asked yet.
            Err(crypt::Locked::WrongPassword) if !was_given => {
                Err(locked(crypt::Locked::NeedsPassword))
            }
            Err(e) => Err(locked(e)),
        }
    })
    .await
    .map_err(anyhow::Error::from)?
}

/// [`restore_with`], with a password for a protected backup.
pub async fn restore_opts(
    db: &Db,
    uploads: &Path,
    path: &Path,
    options: &RestoreOptions,
) -> AppResult<Restored> {
    let _busy = match BUSY.try_lock() {
        Ok(busy) => busy,
        Err(_) => {
            tracing::info!("restore: waiting for a backup or the daily clean-up to finish");
            BUSY.lock().await
        }
    };
    tracing::debug!("restore: opening {}", path.display());
    let unlocked = unlock(db, path, options.password.as_deref()).await?;
    tracing::debug!(
        "restore: {}",
        if unlocked.key.is_some() {
            "the backup is protected and opened"
        } else {
            "the backup isn't protected"
        }
    );
    // What this server protects its backups with now, to keep doing so.
    let password_before = saved_password(db).await.ok().flatten();
    let path = path.to_path_buf();
    // A file that isn't a usable backup is the caller's mistake (400).
    let invalid = |e: anyhow::Error| AppError::BadRequest(format!("{e:#}"));
    let (plan, path, unlocked) =
        tokio::task::spawn_blocking(move || plan(&path, &unlocked).map(|p| (p, path, unlocked)))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(invalid)?;
    let secrets = usable_secrets(plan.secrets(), options.without_secrets)?;
    tracing::debug!(
        "restore: the backup from {} checks out: {} tables{}, {} saved secrets{}; writing it",
        plan.created_at(),
        plan.tables().len(),
        if matches!(plan, Plan::Stream(_)) {
            ", streamed"
        } else {
            ""
        },
        secrets.len(),
        if options.without_secrets {
            " (left out as asked)"
        } else {
            ""
        }
    );

    let mut tx = db.begin().await?;
    write_plan(&mut tx, &plan, &path, &unlocked).await?;
    write_secrets(&mut tx, &secrets).await?;
    // A backup from before every account had a Shelf: each gets one now,
    // as at start-up, so none is without it until a restart. (Not in
    // `write_plan`: checking a backup counts the rows it loads.)
    crate::repo::lookups::make_shelves_in(&mut tx).await?;
    // The restored humidity readings aren't thinned as far as this
    // server's were: the next clean-up goes through all of them.
    crate::repo::retention::forget_thinning(&mut tx).await?;
    // A connector that was waiting to be paired came back without its code,
    // which a backup doesn't hold, so it could never be paired: it goes.
    // (Not in `write_plan` either, for the same reason as the shelves.)
    crate::repo::connectors::sweep_unpaired_in(&mut tx, crate::db::now()).await?;
    // A connector removed since the backup was made comes back with its key,
    // which was revoked, perhaps because it leaked. The keys of removed
    // connectors are remembered apart from the backup, which a restore leaves
    // as they are: each such connector is removed again, and is paired anew.
    // (The tunnels are all closed once this is saved.)
    let dropped = crate::repo::connectors::drop_removed_in(&mut tx).await?;
    if dropped > 0 {
        tracing::info!("restore: left out {dropped} Rollcall Connectors that were removed");
    }

    // The photo files go in before the commit, so the rows never name a file
    // that isn't there. If the commit fails, the startup cleanup removes them.
    let uploads_dir = uploads.to_path_buf();
    let (photos, unlocked) = tokio::task::spawn_blocking(move || {
        extract_photos(&path, &uploads_dir, &unlocked).map(|n| (n, unlocked))
    })
    .await
    .map_err(anyhow::Error::from)??;
    tracing::debug!("restore: {photos} files put back; saving");
    tx.commit().await?;

    // The backup's own saved password came back with its secrets, if it
    // had one this server can read. Without that, backups stay protected:
    // with the password this backup was opened with (so a new server
    // protects its backups the same way), or else with the one this
    // server had, so restoring a backup from before there was a password
    // doesn't quietly turn protection off.
    if let Some(password) = unlocked.password.as_ref().or(password_before.as_ref()) {
        let kept = db
            .run(
                q("UPDATE app_settings SET backup_password = $1 WHERE backup_password IS NULL")
                    .bind(crate::secrets::seal(password)),
            )
            .await;
        if let Err(e) = kept {
            tracing::warn!("restore: could not keep the backup password: {e}");
        }
    }
    if let Err(e) = crate::repo::photos::remove_orphan_files(db, uploads).await {
        tracing::warn!("restore: could not clean up old photo files: {e}");
    }
    if let Err(e) = crate::repo::library::remove_orphan_files(db, uploads).await {
        tracing::warn!("restore: could not clean up old model files: {e}");
    }
    // A backup from before costs were kept with each print has none.
    if let Err(e) = crate::repo::snapshots::backfill(db).await {
        tracing::warn!("restore: could not record costs for older history: {e}");
    }
    let count = |t: &str| plan.count(t);
    let restored = Restored {
        created_at: plan.created_at(),
        users: count("users"),
        spools: count("spools"),
        photos,
    };
    tracing::info!(
        users = restored.users,
        spools = restored.spools,
        photos = restored.photos,
        "restored the backup from {}",
        plan.created_at()
    );
    Ok(restored)
}

/// The most a backup's data (every table, as JSON) unpacks to when it's
/// read whole (one made before 0.8.0, see [`plan`]), so a ZIP made to
/// unpack to more can't fill the memory. A streamed one is limited a row
/// at a time instead (see `stream::MAX_ROW_BYTES`).
const MAX_DATA_BYTES: u64 = 512 * 1024 * 1024;

/// A backup file as the zip reader reads it: as it is, or decrypted a
/// chunk at a time.
pub(super) enum Source {
    Plain(std::fs::File),
    Protected(Box<crypt::Reader<std::fs::File>>),
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(f) => f.read(buf),
            Self::Protected(r) => r.read(buf),
        }
    }
}

impl std::io::Seek for Source {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Plain(f) => f.seek(to),
            Self::Protected(r) => r.seek(to),
        }
    }
}

pub(super) fn open_zip(path: &Path, unlocked: &Unlocked) -> Result<zip::ZipArchive<Source>> {
    let opening = || format!("opening {}", path.display());
    let source = match &unlocked.key {
        None => Source::Plain(std::fs::File::open(path).with_context(opening)?),
        Some(key) => Source::Protected(Box::new(key.reader(path).with_context(opening)?)),
    };
    zip::ZipArchive::new(source).context("this isn't a Rollcall backup (not a zip file)")
}

/// A backup checked and ready to put back: streamed a row at a time
/// (made by 0.8.0 or later, see [`super::stream`]), or read whole.
pub(super) enum Plan {
    Stream(super::stream::Scan),
    Whole(Box<Data>, Rows),
}

impl Plan {
    pub fn created_at(&self) -> chrono::DateTime<chrono::Utc> {
        match self {
            Self::Stream(s) => s.created_at,
            Self::Whole(d, _) => d.created_at,
        }
    }

    /// Every table in the file and how many rows it has.
    pub fn tables(&self) -> Vec<(String, usize)> {
        match self {
            Self::Stream(s) => s.tables.clone(),
            Self::Whole(d, _) => d.tables.iter().map(|(t, r)| (t.clone(), r.len())).collect(),
        }
    }

    /// How many rows the file has of `table`.
    pub fn count(&self, table: &str) -> usize {
        match self {
            Self::Stream(s) => s.count(table),
            Self::Whole(d, _) => d.tables.get(table).map_or(0, Vec::len),
        }
    }

    /// How many rows go into `table`.
    pub fn rows_of(&self, table: &str) -> usize {
        match self {
            Self::Stream(s) => s.count(table),
            Self::Whole(_, rows) => rows
                .iter()
                .find(|(t, ..)| t.name == table)
                .map_or(0, |(_, _, v)| v.len()),
        }
    }

    pub fn secrets(&self) -> &[super::SavedSecret] {
        match self {
            Self::Stream(s) => &s.secrets,
            Self::Whole(d, _) => &d.secrets,
        }
    }

    /// The photos (`photos/…`), model files (`models/…`) and invoice PDFs
    /// (`documents/…`) the rows name.
    pub fn files(&self) -> Vec<String> {
        match self {
            Self::Stream(s) => s.files.clone(),
            Self::Whole(d, _) => d
                .tables
                .get("photos")
                .into_iter()
                .flatten()
                .filter_map(|r| r.get("file_name")?.as_str())
                .map(|n| format!("photos/{n}"))
                .chain(super::model_files(d))
                .chain(super::document_files(d))
                .collect(),
        }
    }
}

/// Reads and checks the backup at `path`: streamed when it can be, else
/// whole.
pub(super) fn plan(path: &Path, unlocked: &Unlocked) -> Result<Plan> {
    match super::stream::scan(path, unlocked) {
        Ok(scan) => Ok(Plan::Stream(scan)),
        Err(e) if e.is::<super::stream::NotStreamable>() => {
            let data = read_data(path, unlocked)?;
            let rows = check(&data)?;
            Ok(Plan::Whole(Box::new(data), rows))
        }
        Err(e) => Err(e),
    }
}

/// Replaces every table's rows with the backup's.
pub(super) async fn write_plan(
    tx: &mut Tx,
    plan: &Plan,
    path: &Path,
    unlocked: &Unlocked,
) -> Result<()> {
    match plan {
        Plan::Whole(_, rows) => write_tables(tx, rows).await,
        Plan::Stream(scan) => {
            // A backup with no exchange rates (one made before Rollcall had
            // them) leaves the rates here as they are.
            let keep: &[&str] = if scan.count("exchange_rates") == 0 {
                &["exchange_rates"]
            } else {
                &[]
            };
            empty_tables(tx, keep).await?;
            super::stream::insert(tx, path, unlocked, scan).await?;
            let has_roles = scan
                .columns
                .get("users")
                .is_some_and(|c| c.contains(&"role"));
            let has_delivery = scan
                .columns
                .get("orders")
                .is_some_and(|c| c.contains(&"delivery_method"));
            finish_tables(tx, has_roles, has_delivery).await
        }
    }
}

pub(super) fn read_data(path: &Path, unlocked: &Unlocked) -> Result<Data> {
    let mut zip = open_zip(path, unlocked)?;
    let mut entry = zip
        .by_name(DATA_FILE)
        .map_err(|_| anyhow!("this isn't a Rollcall backup (no {DATA_FILE})"))?;
    // What it unpacks to is counted: the size the ZIP gives is only its word.
    let mut text = String::new();
    (&mut entry)
        .take(MAX_DATA_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_DATA_BYTES {
        bail!(
            "this backup's data is larger than Rollcall restores ({} MB)",
            MAX_DATA_BYTES / 1024 / 1024
        );
    }
    let mut data: Data = serde_json::from_str(&text).context("reading the backup's data")?;
    if data.format != FORMAT {
        bail!("this isn't a Rollcall backup");
    }
    if data.version > VERSION {
        bail!("this backup is from a newer version of Rollcall; update Rollcall first");
    }
    older_channel_urls(&mut data);
    Ok(data)
}

/// A backup from before a notification channel's address was a saved
/// secret has it in the table, as typed. It goes back with the saved
/// secrets instead, encrypted when this server encrypts them.
fn older_channel_urls(data: &mut Data) {
    let Some(channels) = data.tables.get_mut("notification_channels") else {
        return;
    };
    for row in channels {
        data.secrets.extend(super::stream::older_channel_url(row));
    }
}

/// Tables that older versions backed up and this one no longer has (phone
/// scanning, Stripe payment links, a WooCommerce store). A backup that has
/// them restores without them.
pub(super) const RETIRED: &[&str] = &[
    "barcodes",
    "stripe_accounts",
    "stripe_links",
    "woo_accounts",
];

/// Columns that older versions backed up and this one keeps elsewhere: a
/// spool's one NFC tag, now a row of `spool_tags` (see [`older_tags`]). Or
/// has no use for: which WooCommerce order one was.
pub(super) const RETIRED_COLUMNS: &[(&str, &str)] =
    &[("spools", "nfc_uid"), ("orders", "store_ref")];

/// The `spool_tags` rows of a backup from before spools could have several
/// NFC tags, from each spool's `nfc_uid`. As when the database itself was
/// migrated, should two spools have had the same tag, the one changed last
/// keeps it.
fn older_tags(data: &Data) -> Result<Vec<Vec<Arg>>> {
    let spools = data
        .tables
        .get("spools")
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut tagged: Vec<_> = spools
        .iter()
        .filter_map(|row| {
            let uid = crate::repo::spool_tags::normalize(row.get("nfc_uid")?.as_str()?)?;
            let owner = row.get("owner_id").filter(|v| !v.is_null())?;
            let changed = row.get("updated_at").and_then(Value::as_str).unwrap_or("");
            Some((changed, owner, uid, row.get("id")?))
        })
        .collect();
    tagged.sort_by(|a, b| b.0.cmp(a.0));
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for (_, owner, uid, id) in tagged {
        if !seen.insert((owner.to_string(), uid.clone())) {
            continue;
        }
        rows.push(vec![
            from_json(Kind::Uuid, owner).context("spools, owner_id")?,
            from_json(Kind::Text, &Value::String(uid)).context("spools, nfc_uid")?,
            from_json(Kind::Uuid, id).context("spools, id")?,
        ]);
    }
    Ok(rows)
}

/// Makes a backup from before dryers had their own list restore the way the
/// database migration changes them: each equipment item a drying session
/// used becomes a dryer with the same id, with a slot for each spool drying
/// in it (at least one, at most 32), and leaves the equipment list, with
/// its photos and installs. A name that two of an owner's dryers share gets
/// " (2)", " (3)" on the later ones (cut to 190 characters first). A spool
/// with two sessions running keeps only the newest running; the others are
/// over now, as `other`. Running sessions get slots 1, 2, 3 in the order
/// they started. An item with no owner stays equipment; its sessions keep
/// only its name.
fn older_dryers(data: &mut Data) {
    let text = |row: &Map<String, Value>, key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let running = |s: &Map<String, Value>| s.get("ended_at").is_none_or(Value::is_null);
    if let Some(sessions) = data.tables.get_mut("drying_sessions") {
        let started = |s: &Map<String, Value>| (text(s, "started_at"), text(s, "id"));
        let mut newest: HashMap<String, (String, String)> = HashMap::new();
        for s in sessions.iter().filter(|s| running(s)) {
            let spool = text(s, "spool_id");
            if !spool.is_empty() && newest.get(&spool).is_none_or(|n| started(s) > *n) {
                newest.insert(spool, started(s));
            }
        }
        let at = Value::String(chrono::Utc::now().to_rfc3339());
        for s in sessions.iter_mut().filter(|s| running(s)) {
            if newest
                .get(&text(s, "spool_id"))
                .is_some_and(|n| *n != started(s))
            {
                s.insert("ended_at".into(), at.clone());
                s.insert("ended_by".into(), "other".into());
            }
        }
    }
    let used: HashSet<String> = data.tables["drying_sessions"]
        .iter()
        .map(|s| text(s, "dryer_id"))
        .collect();
    let equipment = data.tables.remove("equipment").unwrap_or_default();
    let (mut moved, kept): (Vec<_>, Vec<_>) = equipment.into_iter().partition(|e| {
        used.contains(&text(e, "id")) && e.get("owner_id").is_some_and(|o| !o.is_null())
    });
    let names: HashMap<String, Value> = moved
        .iter()
        .chain(&kept)
        .map(|e| (text(e, "id"), e.get("name").cloned().unwrap_or(Value::Null)))
        .collect();
    let sessions = data.tables.get_mut("drying_sessions").expect("sessions");
    let mut open: HashMap<String, i64> = HashMap::new();
    for s in sessions.iter().filter(|s| running(s)) {
        *open.entry(text(s, "dryer_id")).or_default() += 1;
    }

    // Name clashes are settled in the order the dryers were made.
    moved.sort_by_key(|e| (text(e, "created_at"), text(e, "id")));
    let mut seen: HashMap<(String, String), i64> = HashMap::new();
    let mut dryers = Vec::new();
    for e in &moved {
        let id = text(e, "id");
        let name = text(e, "name");
        let n = seen
            .entry((text(e, "owner_id"), name.to_lowercase()))
            .or_default();
        *n += 1;
        let name = if *n == 1 {
            name
        } else {
            format!("{} ({n})", name.chars().take(190).collect::<String>())
        };
        let mut row = Map::new();
        for key in [
            "id",
            "owner_id",
            "model",
            "notes",
            "created_at",
            "updated_at",
        ] {
            row.insert(key.into(), e.get(key).cloned().unwrap_or(Value::Null));
        }
        row.insert("name".into(), name.into());
        let slots = open.get(&id).copied().unwrap_or(0).clamp(1, 32);
        row.insert("slots".into(), slots.into());
        dryers.push(row);
    }
    let moved_ids: HashSet<String> = moved.iter().map(|e| text(e, "id")).collect();

    // Slots count up in start order, separately for running and finished.
    let mut order: Vec<usize> = (0..sessions.len()).collect();
    order.sort_by_key(|&i| (text(&sessions[i], "started_at"), text(&sessions[i], "id")));
    let mut next: HashMap<(String, bool), i64> = HashMap::new();
    for i in order {
        let s = &mut sessions[i];
        let dryer = text(s, "dryer_id");
        let is_running = running(s);
        let n = next.entry((dryer.clone(), is_running)).or_default();
        *n += 1;
        let slot = (moved_ids.contains(&dryer) && is_running && *n <= 32).then_some(*n);
        s.insert("slot".into(), slot.map_or(Value::Null, Into::into));
        s.insert(
            "dryer_name".into(),
            names.get(&dryer).cloned().unwrap_or(Value::Null),
        );
        if !moved_ids.contains(&dryer) {
            s.insert("dryer_id".into(), Value::Null);
        }
    }

    for table in ["photos", "equipment_installs"] {
        if let Some(rows) = data.tables.get_mut(table) {
            rows.retain(|r| !moved_ids.contains(&text(r, "equipment_id")));
        }
    }
    data.tables.insert("equipment".into(), kept);
    data.tables.insert("dryers".into(), dryers);
}

/// Each table's columns and rows, as values ready to insert.
pub(super) type Rows = Vec<(&'static Table, Vec<&'static str>, Vec<Vec<Arg>>)>;

/// Turns the backup into values, refusing tables or columns this version
/// doesn't know. Columns the backup lacks get their defaults.
pub(super) fn check(data: &Data) -> Result<Rows> {
    // A backup from before dryers had their own list is converted first.
    let converted;
    let data = if data.tables.contains_key("drying_sessions") && !data.tables.contains_key("dryers")
    {
        converted = {
            let mut d = data.clone();
            older_dryers(&mut d);
            d
        };
        &converted
    } else {
        data
    };
    for name in data.tables.keys() {
        if !TABLES.iter().any(|t| t.name == name) && !RETIRED.contains(&name.as_str()) {
            bail!(
                "this backup has a table this version of Rollcall doesn't know ({name}); update Rollcall first"
            );
        }
    }
    let mut out = Vec::new();
    for t in TABLES {
        let rows = data
            .tables
            .get(t.name)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut present: HashSet<&str> = HashSet::new();
        for row in rows {
            for col in row.keys() {
                if RETIRED_COLUMNS.contains(&(t.name, col.as_str())) {
                    continue;
                }
                let Some((c, _)) = t.columns.iter().find(|(c, _)| c == col) else {
                    bail!(
                        "this backup has a column this version of Rollcall doesn't know ({}.{col}); update Rollcall first",
                        t.name
                    );
                };
                present.insert(c);
            }
        }
        let cols: Vec<(&'static str, Kind)> = t
            .columns
            .iter()
            .filter(|(c, _)| present.contains(c))
            .copied()
            .collect();
        let values = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                cols.iter()
                    .map(|(c, k)| {
                        from_json(*k, row.get(*c).unwrap_or(&Value::Null))
                            .with_context(|| format!("{} row {}, {c}", t.name, i + 1))
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        out.push((t, cols.iter().map(|(c, _)| *c).collect(), values));
    }
    if !data.tables.contains_key("spool_tags") {
        let tags = older_tags(data)?;
        if let Some(entry) = out.iter_mut().find(|(t, ..)| t.name == "spool_tags")
            && !tags.is_empty()
        {
            entry.1 = vec!["owner_id", "uid", "spool_id"];
            entry.2 = tags;
        }
    }
    let users = &out
        .iter()
        .find(|(t, ..)| t.name == "users")
        .expect("users")
        .2;
    if users.is_empty() {
        bail!("this backup has no accounts");
    }
    for row in data
        .tables
        .get("photos")
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let name = row.get("file_name").and_then(Value::as_str).unwrap_or("");
        if !photo_name_ok(name) {
            bail!("this backup has a photo with an unexpected file name ({name})");
        }
    }
    let model_rows = data
        .tables
        .get("model_files")
        .map(Vec::as_slice)
        .unwrap_or_default();
    for row in model_rows {
        let name = row.get("file_name").and_then(Value::as_str).unwrap_or("");
        let ok = match row.get("source").and_then(Value::as_str) {
            Some("upload") => photo_name_ok(name),
            _ => crate::model_files::safe_relative(name).is_some(),
        };
        if !ok {
            bail!("this backup has a model file with an unexpected name ({name})");
        }
    }
    for row in data
        .tables
        .get("models")
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if let Some(name) = row.get("thumbnail").and_then(Value::as_str)
            && !photo_name_ok(name)
        {
            bail!("this backup has a model picture with an unexpected name ({name})");
        }
    }
    Ok(out)
}

pub(super) async fn write_tables(tx: &mut Tx, rows: &Rows) -> Result<()> {
    let no_rates = rows
        .iter()
        .any(|(t, _, values)| t.name == "exchange_rates" && values.is_empty());
    let keep: &[&str] = if no_rates { &["exchange_rates"] } else { &[] };
    empty_tables(tx, keep).await?;
    for (t, cols, values) in rows {
        insert_rows(tx, t, cols, values, 1).await?;
    }
    let has_roles = rows
        .iter()
        .any(|(t, cols, _)| t.name == "users" && cols.contains(&"role"));
    let has_delivery = rows
        .iter()
        .any(|(t, cols, _)| t.name == "orders" && cols.contains(&"delivery_method"));
    finish_tables(tx, has_roles, has_delivery).await
}

/// A backup from before orders had a delivery method comes back with every
/// order shipping: one waiting for pickup, or with Pickup as its carrier,
/// is picked up instead, as the database migration has it.
async fn older_delivery(tx: &mut Tx) -> Result<()> {
    tx.run(q("UPDATE orders SET delivery_method = 'pickup' \
         WHERE status = 'pickup' OR lower(trim(carrier)) = 'pickup'"))
        .await
        .context("setting the delivery method of older orders")?;
    Ok(())
}

/// Empties every table but the settings and `keep`, the ones pointing at
/// others first, and signs everyone out.
async fn empty_tables(tx: &mut Tx, keep: &[&str]) -> Result<()> {
    tx.run(q("DELETE FROM sessions")).await?;
    for t in TABLES.iter().rev() {
        if t.name != "app_settings" && !keep.contains(&t.name) {
            tx.run(q(format!("DELETE FROM {}", t.name)))
                .await
                .with_context(|| format!("emptying {}", t.name))?;
        }
    }
    Ok(())
}

/// Puts `values` (in `cols`) into `t`; the settings' one row is updated.
/// `first` is the number of the first row in the table, for errors.
pub(super) async fn insert_rows(
    tx: &mut Tx,
    t: &Table,
    cols: &[&str],
    values: &[Vec<Arg>],
    first: usize,
) -> Result<()> {
    if values.is_empty() {
        return Ok(());
    }
    let backend = tx.backend();
    let sql = if t.name == "app_settings" {
        let sets: Vec<String> = cols
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{c} = ${}", i + 1))
            .collect();
        format!("UPDATE app_settings SET {}", sets.join(", "))
    } else {
        let marks: Vec<String> = (1..=cols.len()).map(|i| format!("${i}")).collect();
        // PostgreSQL makes its own ids for weight events unless told not to.
        let overriding = if backend == Backend::Postgres && t.name == "spool_weight_events" {
            " OVERRIDING SYSTEM VALUE"
        } else {
            ""
        };
        format!(
            "INSERT INTO {} ({}){overriding} VALUES ({})",
            t.name,
            cols.join(", "),
            marks.join(", ")
        )
    };
    for (i, row) in values.iter().enumerate() {
        let mut query = q(sql.clone());
        for v in row {
            query = query.bind(v.clone());
        }
        tx.run(query)
            .await
            .with_context(|| format!("restoring {} row {}", t.name, first + i))?;
    }
    Ok(())
}

/// What follows the rows: the counters PostgreSQL keeps, the accounts'
/// roles, drying sessions older backups lack, and how their orders reach
/// the customer.
async fn finish_tables(tx: &mut Tx, has_roles: bool, has_delivery: bool) -> Result<()> {
    if tx.backend() == Backend::Postgres {
        tx.run(q(
            "SELECT setval(pg_get_serial_sequence('spool_weight_events', 'id'), \
             coalesce((SELECT max(id) FROM spool_weight_events), 0) + 1, false)",
        ))
        .await?;
        // The Spoolman API's numbers go on from the highest ever given, here
        // or in the backup, so none is given to a second spool (SQLite and
        // MySQL keep counting up by themselves).
        for table in [
            "spoolman_spool_ids",
            "spoolman_filament_ids",
            "spoolman_vendor_ids",
        ] {
            tx.run(q(format!(
                "SELECT setval(pg_get_serial_sequence('{table}', 'id'), \
                 greatest(coalesce((SELECT max(id) FROM {table}), 0), \
                          (SELECT last_value FROM {table}_id_seq)) + 1, false)"
            )))
            .await?;
        }
    }
    settle_roles(tx, has_roles).await?;
    // A backup from before every way into Drying started a drying session
    // can have a spool drying without one: it gets one, as the database
    // migration gives it.
    crate::repo::drying::start_missing(tx)
        .await
        .context("starting drying sessions for drying spools")?;
    if !has_delivery {
        older_delivery(tx).await?;
    }
    // A backup from before orders had the day they were ordered: the day
    // they were made, in UTC, as the database migration gives it.
    let made_on = match tx.backend() {
        Backend::Sqlite => "substr(created_at, 1, 10)",
        Backend::Postgres => "(created_at AT TIME ZONE 'UTC')::date",
        Backend::MySql => "DATE(created_at)",
    };
    tx.run(q(format!(
        "UPDATE orders SET ordered_on = {made_on} WHERE ordered_on IS NULL"
    )))
    .await
    .context("dating older orders")?;
    // A backup from before refunds: every payment is a payment.
    tx.run(q(
        "UPDATE order_payments SET kind = 'payment' WHERE kind IS NULL",
    ))
    .await
    .context("marking older payments")?;
    // A backup from before tax rates: every order's tax stays as it was
    // typed, collected by the seller, every item taxable, and tax is off,
    // as the database migration gives them.
    for (sql, what) in [
        (
            "UPDATE orders SET tax_included = 0, tax_mode = 'manual', \
             tax_collected_by = 'seller' WHERE tax_mode IS NULL",
            "keeping older orders' typed tax",
        ),
        (
            "UPDATE order_items SET taxable = TRUE WHERE taxable IS NULL",
            "making older items taxable",
        ),
        (
            "UPDATE user_settings SET tax_enabled = FALSE WHERE tax_enabled IS NULL",
            "leaving tax off for older settings",
        ),
        // From before items had a SKU, when an Etsy item's was in its notes.
        (
            "UPDATE order_items SET sku = trim(substr(notes, 5)), notes = NULL \
             WHERE sku IS NULL AND notes LIKE 'SKU %' AND length(notes) <= 104 \
             AND order_id IN (SELECT id FROM orders \
             WHERE source = 'Etsy' AND external_ref IS NOT NULL)",
            "moving older Etsy items' SKUs out of their notes",
        ),
        // From before the importer said who collected an Etsy order's tax,
        // as the database migration marks them.
        (
            "UPDATE orders SET tax_collected_by = CASE \
             WHEN upper(trim((SELECT a.country_code FROM customer_addresses a \
             WHERE a.id = orders.address_id))) = 'US' THEN 'marketplace' \
             ELSE 'unknown' END \
             WHERE source = 'Etsy' AND external_ref IS NOT NULL AND tax > 0 \
             AND tax_collected_by = 'seller'",
            "saying who collected older Etsy orders' tax",
        ),
    ] {
        tx.run(q(sql)).await.context(what)?;
    }
    // A backup from before invoice numbers: orders past Quote get theirs.
    crate::repo::orders::number_missing(tx)
        .await
        .context("numbering older invoices")?;
    // A backup from before customer_sources keeps each Etsy buyer's id on
    // their customer: it moves to customer_sources (one already there is
    // left as it is, so a newer backup is unchanged).
    let backend = tx.backend();
    tx.run(q(crate::db::insert_ignore(
        backend,
        "INSERT INTO customer_sources (owner_id, source, external_id, customer_id) \
         SELECT owner_id, 'etsy', etsy_buyer_id, id FROM customers \
         WHERE etsy_buyer_id IS NOT NULL",
    )))
    .await
    .context("keeping older Etsy buyers")?;
    Ok(())
}

/// A backup from before accounts had roles says only who is an admin, and
/// its accounts would all come back as members: its admins get their role
/// from `is_admin`, and everyone else is a member. Either way `is_admin`
/// then says what the role says, as it does everywhere else. (API tokens
/// from such a backup come back with full access, as they had.)
async fn settle_roles(tx: &mut Tx, has_roles: bool) -> Result<()> {
    if !has_roles {
        tx.run(q("UPDATE users SET role = 'admin' WHERE is_admin"))
            .await
            .context("giving the backup's admins their role")?;
    }
    tx.run(q("UPDATE users SET is_admin = $1 WHERE role = 'admin'").bind(true))
        .await?;
    tx.run(q("UPDATE users SET is_admin = $1 WHERE role <> 'admin'").bind(false))
        .await?;
    Ok(())
}

/// Writes the backup's photos into `uploads`. Returns how many.
fn extract_photos(path: &Path, uploads: &Path, unlocked: &Unlocked) -> Result<usize> {
    std::fs::create_dir_all(uploads)?;
    let mut zip = open_zip(path, unlocked)?;
    let mut n = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        // A name that isn't valid text can't be one of ours.
        let Ok(full) = entry.name() else { continue };
        let (dir, name) = if let Some(n) = full.strip_prefix("photos/") {
            (uploads.to_path_buf(), n.to_string())
        } else if let Some(n) = full.strip_prefix("models/") {
            (uploads.join("models"), n.to_string())
        } else if let Some(n) = full.strip_prefix("documents/") {
            (uploads.join(super::DOCUMENTS), n.to_string())
        } else {
            continue;
        };
        if !photo_name_ok(&name) || !entry.is_file() {
            continue;
        }
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(&name);
        let tmp = dir.join(format!(".{name}.restoring"));
        let mut out = std::fs::File::create(&tmp)?;
        std::io::copy(&mut entry, &mut out)?;
        out.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn data(tables: &[&str]) -> Data {
        Data {
            format: "rollcall".into(),
            version: 1,
            created_at: Utc::now(),
            database: "sqlite".into(),
            tables: tables.iter().map(|t| (t.to_string(), Vec::new())).collect(),
            secrets: Vec::new(),
        }
    }

    #[test]
    fn retired_tables_are_skipped() {
        // These backups have no accounts, so both fail, but only the
        // unknown table is refused for being unknown.
        let unknown = |tables: &[&str]| match check(&data(tables)) {
            Ok(_) => false,
            Err(e) => e.to_string().contains("doesn't know"),
        };
        assert!(!unknown(&["spools", "barcodes"]));
        assert!(unknown(&["spools", "mystery"]));
    }

    #[test]
    fn an_older_spools_tag_becomes_a_spool_tag() {
        let owner = uuid::Uuid::new_v4().to_string();
        let row = |id: &str, uid: Option<&str>, changed: &str| {
            serde_json::json!({
                "id": id, "owner_id": owner, "nfc_uid": uid, "updated_at": changed,
            })
            .as_object()
            .unwrap()
            .clone()
        };
        let (a, b) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let mut d = data(&[]);
        d.tables.insert(
            "spools".into(),
            vec![
                row(&a, Some("04:a2"), "2026-01-01T00:00:00Z"),
                // The same tag, on a spool changed later: it keeps it.
                row(&b, Some("04A2"), "2026-02-01T00:00:00Z"),
                row(
                    &uuid::Uuid::new_v4().to_string(),
                    None,
                    "2026-03-01T00:00:00Z",
                ),
            ],
        );
        let tags = older_tags(&d).unwrap();
        assert_eq!(tags.len(), 1);
        assert!(matches!(&tags[0][1], Arg::Text(Some(t)) if t == "04A2"));
        assert!(matches!(&tags[0][2], Arg::Uuid(Some(id)) if id.to_string() == b));
    }

    #[test]
    fn an_older_channel_address_goes_back_as_a_secret() {
        let id = uuid::Uuid::new_v4();
        let mut d = data(&[]);
        d.tables.insert(
            "notification_channels".into(),
            rows(vec![
                serde_json::json!({ "id": id.to_string(), "kind": "slack", "url": "https://hooks.example/x" }),
                serde_json::json!({ "id": uuid::Uuid::new_v4().to_string(), "kind": "email", "url": null }),
            ]),
        );
        older_channel_urls(&mut d);
        assert!(
            d.tables["notification_channels"]
                .iter()
                .all(|r| !r.contains_key("url"))
        );
        assert_eq!(d.secrets.len(), 1);
        let s = &d.secrets[0];
        assert_eq!(
            (s.column.as_str(), s.row, s.value.as_str()),
            ("url", Some(id), "https://hooks.example/x")
        );
    }

    fn rows(items: Vec<Value>) -> Vec<serde_json::Map<String, Value>> {
        items
            .into_iter()
            .map(|v| v.as_object().unwrap().clone())
            .collect()
    }

    #[test]
    fn an_older_equipment_dryer_becomes_a_dryer() {
        let (owner, dryer, loose) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let (s1, s2, s3) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let session = |id: &str, started: &str, ended: Option<&str>| {
            serde_json::json!({
                "id": id, "dryer_id": dryer, "started_at": started, "ended_at": ended,
            })
        };
        let mut d = data(&[]);
        d.tables.insert(
            "equipment".into(),
            rows(vec![
                serde_json::json!({"id": dryer, "owner_id": owner, "name": "Sunlu S4",
                    "model": "S4", "notes": "n", "created_at": "2026-01-01T00:00:00Z",
                    "updated_at": "2026-01-02T00:00:00Z"}),
                serde_json::json!({"id": loose, "owner_id": owner, "name": "Hotend"}),
            ]),
        );
        d.tables.insert(
            "drying_sessions".into(),
            rows(vec![
                // Listed out of order: slots follow the start time.
                session(&s2, "2026-03-02T00:00:00Z", None),
                session(&s1, "2026-03-01T00:00:00Z", None),
                session(&s3, "2026-02-01T00:00:00Z", Some("2026-02-02T00:00:00Z")),
            ]),
        );
        d.tables.insert(
            "photos".into(),
            rows(vec![
                serde_json::json!({"id": "p1", "equipment_id": dryer}),
                serde_json::json!({"id": "p2", "equipment_id": loose}),
            ]),
        );
        d.tables.insert(
            "equipment_installs".into(),
            rows(vec![
                serde_json::json!({"id": "i1", "equipment_id": dryer}),
                serde_json::json!({"id": "i2", "equipment_id": loose}),
            ]),
        );

        older_dryers(&mut d);

        let dryers = &d.tables["dryers"];
        assert_eq!(dryers.len(), 1);
        assert_eq!(dryers[0]["id"], dryer);
        assert_eq!(dryers[0]["name"], "Sunlu S4");
        assert_eq!(dryers[0]["model"], "S4");
        assert_eq!(dryers[0]["slots"], 2);
        let slot = |id: &str| {
            let s = d.tables["drying_sessions"]
                .iter()
                .find(|s| s["id"] == id)
                .unwrap();
            assert_eq!(s["dryer_id"], dryer);
            assert_eq!(s["dryer_name"], "Sunlu S4");
            s["slot"].clone()
        };
        assert_eq!(slot(&s1), 1);
        assert_eq!(slot(&s2), 2);
        assert!(slot(&s3).is_null());
        let left = |t: &str| d.tables[t].len();
        assert_eq!(left("equipment"), 1);
        assert_eq!(d.tables["equipment"][0]["id"], loose);
        assert_eq!(left("photos"), 1);
        assert_eq!(left("equipment_installs"), 1);
    }

    #[test]
    fn older_dryers_that_clash_or_have_no_owner() {
        let owner = uuid::Uuid::new_v4().to_string();
        let (a, b, orphan) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let s = uuid::Uuid::new_v4().to_string();
        let mut d = data(&[]);
        d.tables.insert(
            "equipment".into(),
            rows(vec![
                serde_json::json!({"id": b, "owner_id": owner, "name": "DRYER",
                    "created_at": "2026-02-01T00:00:00Z"}),
                serde_json::json!({"id": a, "owner_id": owner, "name": "dryer",
                    "created_at": "2026-01-01T00:00:00Z"}),
                serde_json::json!({"id": orphan, "owner_id": null, "name": "Old"}),
            ]),
        );
        d.tables.insert(
            "drying_sessions".into(),
            rows(vec![
                serde_json::json!({"id": s, "dryer_id": orphan,
                    "started_at": "2026-03-01T00:00:00Z", "ended_at": null}),
                serde_json::json!({"id": "x", "dryer_id": a,
                    "started_at": "2026-03-01T00:00:00Z", "ended_at": null}),
                serde_json::json!({"id": "y", "dryer_id": b,
                    "started_at": "2026-03-01T00:00:00Z", "ended_at": null}),
            ]),
        );

        older_dryers(&mut d);

        let name = |id: &str| {
            d.tables["dryers"]
                .iter()
                .find(|r| r["id"] == id)
                .map(|r| r["name"].clone())
        };
        assert_eq!(name(&a), Some("dryer".into()));
        assert_eq!(name(&b), Some("DRYER (2)".into()));
        assert_eq!(name(&orphan), None);
        // The ownerless one stays equipment; its session keeps the name only.
        assert_eq!(d.tables["equipment"].len(), 1);
        let kept = &d.tables["drying_sessions"][0];
        assert!(kept["dryer_id"].is_null() && kept["slot"].is_null());
        assert_eq!(kept["dryer_name"], "Old");
    }

    /// A long name that clashes is cut before its " (2)"; a spool with two
    /// sessions running keeps only the newest running.
    #[test]
    fn older_dryers_long_names_and_spools_drying_twice() {
        let owner = uuid::Uuid::new_v4().to_string();
        let (a, b) = (
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let long = "é".repeat(200);
        let mut d = data(&[]);
        d.tables.insert(
            "equipment".into(),
            rows(vec![
                serde_json::json!({"id": a, "owner_id": owner, "name": long,
                    "created_at": "2026-01-01T00:00:00Z"}),
                serde_json::json!({"id": b, "owner_id": owner, "name": long,
                    "created_at": "2026-02-01T00:00:00Z"}),
            ]),
        );
        let session = |id: &str, dryer: &str, started: &str| {
            serde_json::json!({"id": id, "spool_id": "s1", "dryer_id": dryer,
                "started_at": started, "ended_at": null})
        };
        d.tables.insert(
            "drying_sessions".into(),
            rows(vec![
                session("old", &a, "2026-03-01T00:00:00Z"),
                session("new", &b, "2026-03-02T00:00:00Z"),
            ]),
        );

        older_dryers(&mut d);

        let name = |id: &str| {
            d.tables["dryers"].iter().find(|r| r["id"] == id).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(name(&a), long);
        assert_eq!(name(&b), format!("{} (2)", "é".repeat(190)));
        let session = |id: &str| {
            d.tables["drying_sessions"]
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
                .clone()
        };
        let (old, new) = (session("old"), session("new"));
        assert_eq!(old["ended_by"], "other");
        assert!(old["ended_at"].is_string() && old["slot"].is_null());
        assert!(new["ended_at"].is_null());
        assert_eq!(new["slot"], 1);
    }
}
