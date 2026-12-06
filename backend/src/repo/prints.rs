use crate::{
    db::{Db, Dec, OptDec, Query, new_id, now, q, upsert},
    error::{AppError, AppResult},
    gcode::SlicedPrint,
    models::{
        AssignSlot, ByHandPrint, Measured, Print, PrintFilter, PrintOutcome, PrintSlot,
        PrintSlotStatus, PrintSpool, SlicerProfile, SpoolStatus, UsedFilament, WeightAdjustment,
        WeightEventKind,
    },
    repo::{page::Page, spools},
};
use rust_decimal::Decimal;
use std::collections::HashMap;
use uuid::Uuid;

/// The same upload within this many minutes is the same print.
const DUPLICATE_MINUTES: i64 = 10;

/// A slice that isn't printed within this many days is dropped.
const WAIT_DAYS: i64 = 7;

/// Records a print from the slicer. Unless `printed`, it waits: it takes
/// no filament until a connected printer reports it or it's marked printed,
/// and it replaces a waiting slice of the same name, so slicing again while
/// you tweak a model counts once. A `printed` one logs each slot whose spool
/// is known straight away. Returns the print and whether it is new (false
/// for a repeated upload).
pub async fn create(
    pool: &Db,
    me: Uuid,
    name: &str,
    sliced: &SlicedPrint,
    printed: bool,
) -> AppResult<(Print, bool)> {
    drop_old_slices(pool, me).await?;
    let fingerprint = fingerprint(name, sliced);
    let created = insert(
        pool,
        me,
        name,
        sliced,
        fingerprint,
        None,
        &HashMap::new(),
        PrintOutcome::Success,
        "Logged from the slicer",
        !printed,
        None,
    )
    .await?;
    if created.1 && !printed {
        // An earlier slice of the same model, never printed, is replaced.
        // Slices under the slicer's temporary file names are all taken as
        // the same model: the newest is the one about to print.
        let waiting: Vec<(Uuid, String)> = pool
            .all(
                q("SELECT id, name FROM prints WHERE owner_id = $1 AND awaiting_print AND id <> $2")
                    .bind(me)
                    .bind(created.0.id),
            )
            .await?;
        let older: Vec<Uuid> = waiting
            .into_iter()
            .filter_map(|(id, n)| {
                (n.to_lowercase() == name.to_lowercase() || (temp_name(&n) && temp_name(name)))
                    .then_some(id)
            })
            .collect();
        if !older.is_empty() {
            let marks: Vec<String> = (1..=older.len()).map(|i| format!("${i}")).collect();
            let mut delete = q(format!(
                "DELETE FROM prints WHERE id IN ({})",
                marks.join(", ")
            ));
            for id in older {
                delete = delete.bind(id);
            }
            pool.run(delete).await?;
        }
    }
    Ok(created)
}

/// Drops your slices that waited longer than [`WAIT_DAYS`] without printing.
async fn drop_old_slices(pool: &Db, me: Uuid) -> AppResult<()> {
    pool.run(
        q("DELETE FROM prints WHERE owner_id = $1 AND awaiting_print AND created_at < $2")
            .bind(me)
            .bind(now() - chrono::Duration::days(WAIT_DAYS)),
    )
    .await?;
    Ok(())
}

/// A print's name as compared with a printer's job name: letters and
/// digits only, lower case.
fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether a printer's job and a slice are the same print, by name: one
/// starts with the other (a printer adds "_plate_1" and the like).
fn same_job(job: &str, slice: &str) -> bool {
    let (j, n) = (plain(job), plain(slice));
    !j.is_empty() && n.len() >= 3 && (j.starts_with(&n) || n.starts_with(&j))
}

/// Whether a print's name is the slicer's temporary file name, like
/// `.46884.0`, which Bambu Studio hands a script when it slices to send
/// to a printer rather than export: a dot, then dots and digits only.
pub fn temp_name(name: &str) -> bool {
    let n = name.trim();
    n.starts_with('.')
        && n.chars().any(|c| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// How long a slice under a temporary name waits to be taken as the next
/// print a printer reports.
const TEMP_HOURS: i64 = 24;

/// Your newest slice waiting to be printed whose name matches a printer's
/// job, if any. Failing that, your newest slice of the last day under a
/// temporary file name, which can't be matched by name: it takes the job's
/// name.
async fn waiting_slice(pool: &Db, me: Uuid, job_name: &str) -> AppResult<Option<Uuid>> {
    drop_old_slices(pool, me).await?;
    let waiting: Vec<(Uuid, String, chrono::DateTime<chrono::Utc>)> = pool
        .all(
            q(
                "SELECT id, name, created_at FROM prints WHERE owner_id = $1 AND awaiting_print \
               ORDER BY created_at DESC",
            )
            .bind(me),
        )
        .await?;
    if let Some((id, _, _)) = waiting.iter().find(|(_, n, _)| same_job(job_name, n)) {
        return Ok(Some(*id));
    }
    let since = now() - chrono::Duration::hours(TEMP_HOURS);
    let Some((id, _, _)) = waiting
        .iter()
        .find(|(_, n, at)| temp_name(n) && *at >= since)
    else {
        return Ok(None);
    };
    if !job_name.trim().is_empty() {
        pool.run(
            q("UPDATE prints SET name = $2 WHERE id = $1")
                .bind(*id)
                .bind(job_name.trim()),
        )
        .await?;
    }
    Ok(Some(*id))
}

/// Marks a waiting slice printed, now: each slot takes its grams from the
/// spool in `spools`, else the one its slicer preset is known to be, else
/// waits for a spool on the Prints page. `printer` is the printer that
/// reported it, with its job (so that job isn't logged twice).
pub async fn printed(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    printer: Option<(Uuid, &str)>,
    spools: &HashMap<i16, Uuid>,
    finished: bool,
) -> AppResult<Print> {
    let print = get(pool, me, id).await?;
    if !print.awaiting_print {
        return Err(AppError::Conflict(format!(
            "{} is already printed",
            print.name
        )));
    }
    let seconds = match printer {
        Some((printer_id, _)) => super::connections::job_seconds(pool, printer_id).await?,
        None => None,
    };
    // It finished now. A printer that Rollcall saw start it says when that
    // was; marked printed by hand, the start isn't known. When the slice
    // was made (`created_at`) stays as it is.
    let finished_at = now();
    let started_at = seconds.map(|s| finished_at - chrono::Duration::seconds(s));
    // Only one caller gets to confirm it: a printer's report and a tap on
    // Printed it at the same moment mustn't both take the filament.
    let confirmed = pool
        .run(
            q(r#"
        UPDATE prints SET awaiting_print = false, finished_at = $2, started_at = $7,
               printer_id = coalesce($3, printer_id), fingerprint = coalesce($4, fingerprint),
               outcome = $5, duration_s = coalesce($6, duration_s)
        WHERE id = $1 AND awaiting_print
        "#)
            .bind(id)
            .bind(finished_at)
            .bind(printer.map(|(p, _)| p))
            .bind(printer.map(|(p, job)| format!("printer:{p}:{job}")))
            .bind(if finished {
                PrintOutcome::Success
            } else {
                PrintOutcome::Failed
            })
            .bind(seconds.and_then(|d| i32::try_from(d).ok()))
            .bind(started_at),
        )
        .await?;
    if confirmed == 0 {
        return Err(AppError::Conflict(format!(
            "{} is already printed",
            print.name
        )));
    }
    let note = if printer.is_some() {
        "Logged from the printer"
    } else {
        "Logged from the slicer"
    };
    log_known_slots(pool, me, id, spools, note).await?;
    price_power(pool, id).await?;
    let print = get(pool, me, id).await?;
    let from = match (&print.printer_name, printer) {
        (Some(n), Some(_)) => format!("from {n}"),
        (None, Some(_)) => "from the printer".into(),
        (_, None) => "from the slicer".into(),
    };
    // Marked printed by hand is your doing; a printer's report isn't.
    let by = printer.is_none().then_some(me);
    super::activity::print(pool, me, by, &print, &from).await;
    Ok(print)
}

/// Takes each pending slot's grams from the spool `spools` gives for it,
/// or the one its slicer preset is known to be.
async fn log_known_slots(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    spools: &HashMap<i16, Uuid>,
    note: &str,
) -> AppResult<()> {
    let slots: Vec<(i16, Option<String>, Option<String>)> = pool
        .all(
            q("SELECT slot, profile_name, color_hex FROM print_slots \
               WHERE print_id = $1 AND status = 'pending' AND grams IS NOT NULL ORDER BY slot")
            .bind(id),
        )
        .await?;
    for (slot, profile, color) in slots {
        let spool = match (spools.get(&slot), &profile) {
            (Some(id), _) => Some(*id),
            (None, Some(profile)) => match_spool(pool, me, profile, color.as_deref()).await?,
            (None, None) => None,
        };
        if let Some(spool_id) = spool {
            // A spool that's gone or no longer yours leaves the slot waiting,
            // and a slot someone logged or skipped by hand just now is theirs.
            match log_slot(pool, me, id, slot, spool_id, Taking::measured(note)).await {
                Ok(_) => {}
                Err(AppError::NotFound(_) | AppError::Forbidden(_) | AppError::Conflict(_)) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

/// Records a print a connected printer finished (or stopped). `spools` has
/// the spool for each slot the printer said it fed from; the other slots
/// are matched by slicer preset, as for an upload. `job` is the printer's
/// own id for the print, so the same print is never logged twice. A print
/// that stopped early is marked failed.
#[allow(clippy::too_many_arguments)]
pub async fn create_from_printer(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
    name: &str,
    sliced: &SlicedPrint,
    spools: &HashMap<i16, Uuid>,
    finished: bool,
) -> AppResult<(Print, bool)> {
    let fingerprint = format!("printer:{printer_id}:{job}");
    let outcome = if finished {
        PrintOutcome::Success
    } else {
        PrintOutcome::Failed
    };
    // How long it really ran beats the slicer's estimate, unless a finished
    // print took under half of it: Rollcall only saw it partway through.
    let mut sliced = sliced.clone();
    let mut ran = None;
    if let Some(s) = super::connections::job_seconds(pool, printer_id).await?
        && !(finished && sliced.duration_s.is_some_and(|e| s * 2 < e))
    {
        sliced.duration_s = Some(s);
        ran = Some(s);
    }
    let created = insert(
        pool,
        me,
        name,
        &sliced,
        fingerprint,
        Some(printer_id),
        spools,
        outcome,
        "Logged from the printer",
        false,
        ran,
    )
    .await?;
    if created.1 {
        // The printer read its own file, so its record wins over a slice of
        // the same print waiting here. Taken away once the record is there,
        // and only then: asked again for the same job (a printer connection
        // tries again after a failure), no other slice goes.
        if let Some(slice) = waiting_slice(pool, me, name).await? {
            pool.run(q("DELETE FROM prints WHERE id = $1").bind(slice))
                .await?;
        }
        let from = match &created.0.printer_name {
            Some(n) => format!("from {n}"),
            None => "from the printer".into(),
        };
        super::activity::print(pool, me, None, &created.0, &from).await;
    }
    Ok(created)
}

#[allow(clippy::too_many_arguments)]
async fn insert(
    pool: &Db,
    me: Uuid,
    name: &str,
    sliced: &SlicedPrint,
    fingerprint: String,
    printer_id: Option<Uuid>,
    spools: &HashMap<i16, Uuid>,
    outcome: PrintOutcome,
    note: &str,
    awaiting: bool,
    // How long a printer was seen running it, when it was.
    ran_s: Option<i64>,
) -> AppResult<(Print, bool)> {
    if sliced.slots.is_empty() {
        return Err(AppError::BadRequest(
            "no filament use found; send G-code from OrcaSlicer or Bambu Studio".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    // One at a time for each account: the same upload arriving twice at
    // the same moment (a slicer script run twice, a retry) would otherwise
    // find no earlier copy both times, and be logged twice.
    super::settings::lock_account(&mut tx, me).await?;
    let at = now();
    let existing: Option<Uuid> = tx
        .scalar_opt(
            q(format!(
                "SELECT id FROM prints p \
                 WHERE p.owner_id = $3 AND p.fingerprint = $1 AND {PRINTED_AT} > $2 \
                 ORDER BY {PRINTED_AT} DESC LIMIT 1"
            ))
            .bind(&fingerprint)
            .bind(at - chrono::Duration::minutes(DUPLICATE_MINUTES))
            .bind(me),
        )
        .await?;
    if let Some(id) = existing {
        drop(tx);
        return Ok((get(pool, me, id).await?, false));
    }

    let id = new_id();
    // A print that isn't waiting to be printed finished now.
    let finished_at = (!awaiting).then_some(at);
    let started_at = finished_at
        .zip(ran_s)
        .map(|(end, s)| end - chrono::Duration::seconds(s));
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, slicer, printer_preset, fingerprint, owner_id, created_at,
                            printer_id, outcome, duration_s, awaiting_print, started_at,
                            finished_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        "#)
        .bind(id)
        .bind(name)
        .bind(&sliced.slicer)
        .bind(&sliced.printer)
        .bind(&fingerprint)
        .bind(me)
        .bind(at)
        .bind(printer_id)
        .bind(outcome)
        .bind(sliced.duration_s.and_then(|d| i32::try_from(d).ok()))
        .bind(awaiting)
        .bind(started_at)
        .bind(finished_at),
    )
    .await?;
    for s in &sliced.slots {
        tx.run(
            q(r#"
            INSERT INTO print_slots (print_id, slot, grams, profile_name, filament_type, color_hex)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#)
            .bind(id)
            .bind(s.slot)
            .bind(s.grams)
            .bind(&s.profile)
            .bind(&s.filament_type)
            .bind(&s.color_hex),
        )
        .await?;
    }
    tx.commit().await?;

    if !awaiting {
        log_known_slots(pool, me, id, spools, note).await?;
        price_power(pool, id).await?;
    }
    super::library::link_print(pool, me, id, name).await?;
    Ok((get(pool, me, id).await?, true))
}

/// Logs a print again: the same filament from the same spools, for a part
/// printed over and over. Filaments that were skipped stay out; one whose
/// spool wasn't picked waits for one again. It keeps the project and
/// printer, and counts as a success.
pub async fn again(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Print> {
    let old = get(pool, me, id).await?;
    let slots: Vec<&PrintSlot> = old
        .slots
        .iter()
        .filter(|s| s.status != PrintSlotStatus::Skipped && s.grams.is_some())
        .collect();
    let sliced = SlicedPrint {
        slicer: old.slicer.clone(),
        printer: old.printer_preset.clone(),
        slots: slots
            .iter()
            .map(|s| crate::gcode::SlotUsage {
                slot: s.slot,
                grams: s.grams.unwrap_or_default(),
                profile: s.profile_name.clone(),
                filament_type: s.filament_type.clone(),
                color_hex: s.color_hex.clone(),
            })
            .collect(),
        duration_s: old.duration_s.map(i64::from),
    };
    let spools: HashMap<i16, Uuid> = slots
        .iter()
        .filter_map(|s| Some((s.slot, s.spool_id?)))
        .collect();
    let (new, _) = insert(
        pool,
        me,
        &old.name,
        &sliced,
        format!("again:{id}:{}", new_id()),
        old.printer_id,
        &spools,
        PrintOutcome::Success,
        "Printed again",
        false,
        None,
    )
    .await?;
    pool.run(
        q("UPDATE prints SET project_id = coalesce($2, project_id), model_id = coalesce($3, model_id) WHERE id = $1")
            .bind(new.id)
            .bind(old.project_id)
            .bind(old.model_id),
    )
    .await?;
    get(pool, me, new.id).await
}

/// Prices a print's electricity as it is logged, at the watts and rate of
/// that moment: see [`super::snapshots`].
async fn price_power(pool: &Db, id: Uuid) -> AppResult<()> {
    super::snapshots::fill_power(pool, super::snapshots::Prints::One(id)).await?;
    Ok(())
}

/// When a print was printed, for putting prints in order and telling
/// recent ones: when it finished, or for a slice still waiting (and a
/// record from a backup made before prints had a finish time) when it was
/// made. For the `prints` table as `p`.
pub(crate) const PRINTED_AT: &str = "coalesce(p.finished_at, p.created_at)";

fn fingerprint(name: &str, p: &SlicedPrint) -> String {
    let slots: Vec<String> = p
        .slots
        .iter()
        .map(|s| {
            format!(
                "{}:{}:{}",
                s.slot,
                s.grams,
                s.profile.as_deref().unwrap_or("")
            )
        })
        .collect();
    format!(
        "{name}|{}|{}|{}",
        p.slicer.as_deref().unwrap_or(""),
        p.printer.as_deref().unwrap_or(""),
        slots.join(",")
    )
}

/// The spool a slicer preset prints from: the one active (or drying) spool of
/// its filament, or failing that its one sealed spool. None when it's unclear.
/// Only your presets, and spools you can change, count.
///
/// With the print's color for that filament, the preset as remembered in that
/// color comes first. Failing that, a preset remembered for any color only
/// picks a spool of that color, so one preset used for many colors never takes
/// from the wrong one.
pub async fn match_spool(
    pool: &Db,
    me: Uuid,
    profile: &str,
    color: Option<&str>,
) -> AppResult<Option<Uuid>> {
    let rows: Vec<(String, Option<String>, Uuid, SpoolStatus)> = pool
        .all(
            q(format!(
                r#"
        SELECT sp.color_hex, f.color_hex, s.id, s.status
        FROM slicer_profiles sp
        JOIN spools s ON s.filament_id = sp.filament_id
        JOIN filaments f ON f.id = s.filament_id
        WHERE sp.owner_id = $2 AND sp.name = $1 AND s.status IN ('active', 'drying', 'sealed')
          AND {} IN ('owner', 'edit')
        "#,
                super::spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(profile)
            .bind(me),
        )
        .await?;
    let candidates: Vec<(Uuid, SpoolStatus)> = match color.and_then(crate::gcode::hex_color) {
        Some(color) => {
            // The preset remembered in this color wins; one remembered for
            // any color (exported from Rollcall) needs a spool of this color.
            let in_color: Vec<_> = rows
                .iter()
                .filter(|r| !r.0.is_empty() && same_color(&r.0, &color))
                .map(|r| (r.2, r.3))
                .collect();
            if in_color.is_empty() {
                rows.iter()
                    .filter(|r| {
                        r.0.is_empty() && r.1.as_deref().is_some_and(|c| same_color(c, &color))
                    })
                    .map(|r| (r.2, r.3))
                    .collect()
            } else {
                in_color
            }
        }
        None => rows.iter().map(|r| (r.2, r.3)).collect(),
    };
    let open: Vec<Uuid> = candidates
        .iter()
        .filter(|r| r.1 != SpoolStatus::Sealed)
        .map(|r| r.0)
        .collect();
    let sealed: Vec<Uuid> = candidates
        .iter()
        .filter(|r| r.1 == SpoolStatus::Sealed)
        .map(|r| r.0)
        .collect();
    Ok(match (open.as_slice(), sealed.as_slice()) {
        ([one], _) => Some(*one),
        ([], [one]) => Some(*one),
        _ => None,
    })
}

/// How far apart two colors can be and still count as the same: a slicer's
/// "Bambu Green" and the catalog's differ by a few steps at most, while
/// neighbouring colors in a range (Bambu Green, Mistletoe Green) are further.
const SAME_COLOR: i32 = 40;

/// Whether two `#RRGGBB` colors are the same, give or take [`SAME_COLOR`].
pub(crate) fn same_color(a: &str, b: &str) -> bool {
    let rgb = |c: &str| -> Option<[i32; 3]> {
        let h = crate::gcode::hex_color(c)?;
        let v = |i: usize| i32::from_str_radix(&h[i..i + 2], 16).ok();
        Some([v(1)?, v(3)?, v(5)?])
    };
    match (rgb(a), rgb(b)) {
        (Some(a), Some(b)) => {
            let d: i32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
            d <= SAME_COLOR * SAME_COLOR
        }
        _ => false,
    }
}

#[derive(sqlx::FromRow)]
struct SlotRow {
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    status: PrintSlotStatus,
    print_name: String,
    weight_event_id: Option<i64>,
}

fn slot_query(print_id: Uuid, slot: i16) -> Query {
    q(r#"
        SELECT ps.grams, ps.status, p.name AS print_name, ps.weight_event_id
        FROM print_slots ps JOIN prints p ON p.id = ps.print_id
        WHERE ps.print_id = $1 AND ps.slot = $2
        "#)
    .bind(print_id)
    .bind(slot)
}

async fn slot_row(pool: &Db, print_id: Uuid, slot: i16) -> AppResult<SlotRow> {
    pool.opt(slot_query(print_id, slot))
        .await?
        .ok_or(AppError::NotFound("print slot"))
}

/// A slot that isn't waiting for a spool any more.
fn taken() -> AppError {
    AppError::Conflict("this filament is already logged or skipped; undo it first".into())
}

/// A slot that changed between a request reading it and changing it.
fn changed() -> AppError {
    AppError::Conflict(
        "this filament was just changed from somewhere else; reload and try again".into(),
    )
}

/// How a slot's grams come off its spool: the note for the weight history,
/// who measured them, and whether to ask before the spool is used up (see
/// `WeightAdjustment::allow_empty`).
#[derive(Clone, Copy)]
struct Taking<'a> {
    note: &'a str,
    measured: Measured,
    allow_empty: Option<bool>,
}

impl<'a> Taking<'a> {
    /// Grams a slicer or printer gave, taken as they are.
    fn measured(note: &'a str) -> Self {
        Self {
            note,
            measured: Measured::BySlicer,
            allow_empty: None,
        }
    }
}

/// Deducts a pending slot's grams from the spool. The slot is claimed and
/// the spool's weight changed in one transaction: of two requests for the
/// same slot at the same moment, one takes the filament and the other is
/// told the slot is taken, and a failure partway leaves both as they were.
async fn log_slot(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
    taking: Taking<'_>,
) -> AppResult<spools::WeightChange> {
    // Checked here for a quick, plain answer; the claim below is what holds.
    let row = slot_row(pool, print_id, slot).await?;
    if row.status != PrintSlotStatus::Pending {
        return Err(taken());
    }
    if row.grams.is_none() {
        return Err(AppError::BadRequest(
            "enter the grams this print used first".into(),
        ));
    }
    spools::require_edit(pool, me, spool_id).await?;

    let mut tx = pool.begin().await?;
    // The spool's row first, then the slot's: see `spools::lock`.
    spools::lock(&mut tx, spool_id).await?;
    let claimed = tx
        .run(
            q(r#"
            UPDATE print_slots SET status = 'logged', spool_id = $3
            WHERE print_id = $1 AND slot = $2 AND status = 'pending' AND grams IS NOT NULL
            "#)
            .bind(print_id)
            .bind(slot)
            .bind(spool_id),
        )
        .await?;
    if claimed == 0 {
        return Err(taken());
    }
    // Read again now that the slot can't change under us.
    let row: SlotRow = tx.one(slot_query(print_id, slot)).await?;
    // Weights are kept to 0.01 g; never round a real use down to nothing.
    let grams = row
        .grams
        .unwrap_or_default()
        .round_dp(2)
        .max(Decimal::new(1, 2));
    let event = spools::adjust_weight_in(
        &mut tx,
        spool_id,
        WeightAdjustment {
            kind: WeightEventKind::Print,
            delta_g: Some(-grams),
            gross_reading_g: None,
            print_name: Some(row.print_name),
            note: Some(taking.note.into()),
            undoes: None,
            allow_empty: taking.allow_empty,
            measured: taking.measured,
        },
    )
    .await?;
    // What the filament is and costs now stays with the slot.
    super::snapshots::slot_taken(&mut tx, print_id, slot, spool_id, grams, event.id).await?;
    tx.commit().await?;
    Ok(spools::WeightChange {
        spool: spools::get_spool(pool, me, spool_id).await?,
        event,
    })
}

/// Picks the spool for a pending slot, or skips it.
pub async fn assign(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    body: AssignSlot,
) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    if let Some(grams) = body.grams {
        set_grams(pool, print_id, slot, grams).await?;
        if body.spool_id.is_none() && !body.skip {
            return get(pool, me, print_id).await;
        }
    }
    match (body.spool_id, body.skip) {
        (Some(spool_id), false) => {
            let taking = Taking {
                allow_empty: body.allow_empty,
                ..Taking::measured("Logged from the slicer")
            };
            log_slot(pool, me, print_id, slot, spool_id, taking).await?;
            if body.remember.unwrap_or(true) {
                remember_preset(pool, me, print_id, slot, spool_id).await?;
            }
        }
        (None, true) => {
            slot_row(pool, print_id, slot).await?;
            // Only a slot still waiting is skipped: one that was logged at
            // the same moment keeps its spool and its grams.
            let skipped = pool
                .run(
                    q("UPDATE print_slots SET status = 'skipped' \
                       WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
                    .bind(print_id)
                    .bind(slot),
                )
                .await?;
            if skipped == 0 {
                return Err(taken());
            }
        }
        _ => {
            return Err(AppError::BadRequest(
                "give either spool_id or skip: true".into(),
            ));
        }
    }
    get(pool, me, print_id).await
}

/// Remembers that the slot's slicer preset, in the slot's color, is the
/// filament of `spool_id`, so the next print with it is logged by itself.
async fn remember_preset(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
) -> AppResult<()> {
    let row: Option<(Option<String>, Option<String>, Uuid)> = pool
        .opt(
            q("SELECT ps.profile_name, ps.color_hex, s.filament_id \
               FROM print_slots ps, spools s \
               WHERE ps.print_id = $1 AND ps.slot = $2 AND s.id = $3")
            .bind(print_id)
            .bind(slot)
            .bind(spool_id),
        )
        .await?;
    let Some((Some(name), color, filament_id)) = row else {
        return Ok(());
    };
    let color = color
        .as_deref()
        .and_then(crate::gcode::hex_color)
        .unwrap_or_default();
    let sql = upsert(
        pool.backend(),
        "INSERT INTO slicer_profiles (name, color_hex, filament_id, owner_id, updated_at) \
         VALUES ($1, $2, $3, $4, $5)",
        "owner_id, name, color_hex",
        &["filament_id", "updated_at"],
    );
    pool.run(
        q(sql)
            .bind(name)
            .bind(color)
            .bind(filament_id)
            .bind(me)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// Sets the grams of a slot not logged yet, such as one a printer reported
/// without them.
async fn set_grams(pool: &Db, print_id: Uuid, slot: i16, grams: Decimal) -> AppResult<()> {
    if grams <= Decimal::ZERO || grams > Decimal::from(100_000) {
        return Err(AppError::BadRequest(
            "grams must be more than 0 and at most 100000".into(),
        ));
    }
    slot_row(pool, print_id, slot).await?;
    // Never under a slot that was logged at the same moment: its grams are
    // what its spool gave.
    let set = pool
        .run(
            q("UPDATE print_slots SET grams = $3 \
               WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
            .bind(print_id)
            .bind(slot)
            .bind(grams.round_dp(2)),
        )
        .await?;
    if set == 0 {
        return Err(taken());
    }
    Ok(())
}

/// One filament slot of a printer a print fed from, when its grams can't be
/// read: the spool in it, else the tray's material and color.
#[derive(Debug, Clone, Default)]
pub struct UsedTray {
    pub spool_id: Option<Uuid>,
    pub filament_type: Option<String>,
    pub color_hex: Option<String>,
    /// The printer's slot it is, and what a person calls it.
    pub printer_slot: Option<i16>,
    pub label: Option<String>,
    /// The grams the printer's own count suggests (an AMS's percent left),
    /// shown for the person to confirm; never taken off a spool by itself.
    pub estimated_grams: Option<Decimal>,
}

/// Logs a print a connected printer finished whose file couldn't be read:
/// each slot it fed from waits for its grams on the Prints page, with the
/// spool that was in it picked. Returns None when the slicer script already
/// logged a print of that name in the last day, so it isn't counted twice.
pub async fn create_needing_grams(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
    name: &str,
    trays: &[UsedTray],
    finished: bool,
) -> AppResult<Option<Print>> {
    let fingerprint = format!("printer:{printer_id}:{job}");
    let existing: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM prints WHERE owner_id = $1 AND fingerprint = $2")
                .bind(me)
                .bind(&fingerprint),
        )
        .await?;
    if existing.is_some() {
        return Ok(None);
    }
    // The slice waiting for this print has its grams: it's printed now.
    if let Some(slice) = waiting_slice(pool, me, name).await? {
        let print = get(pool, me, slice).await?;
        // With one filament, the tray it fed from is its spool.
        let mut spools = HashMap::new();
        if let ([slot], [tray]) = (print.slots.as_slice(), trays)
            && let Some(spool) = tray.spool_id
        {
            spools.insert(slot.slot, spool);
        }
        return Ok(Some(
            printed(pool, me, slice, Some((printer_id, job)), &spools, finished).await?,
        ));
    }
    // A slice logged as printed straight away (`printed=true`) in the
    // last day is this print too.
    let recent: Vec<String> = pool
        .column(
            q(format!(
                "SELECT p.name FROM prints p WHERE p.owner_id = $1 AND p.printer_id IS NULL \
                 AND NOT p.awaiting_print AND p.fingerprint NOT LIKE 'by-hand:%' \
                 AND {PRINTED_AT} > $2"
            ))
            .bind(me)
            .bind(now() - chrono::Duration::hours(24)),
        )
        .await?;
    if recent.iter().any(|n| same_job(name, n)) {
        return Ok(None);
    }
    let trays: Vec<UsedTray> = if trays.is_empty() {
        vec![UsedTray::default()]
    } else {
        trays.to_vec()
    };
    let seconds = super::connections::job_seconds(pool, printer_id).await?;
    let at = now();
    let mut tx = pool.begin().await?;
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at, printer_id, outcome,
                            duration_s, started_at, finished_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $5)
        "#)
        .bind(id)
        .bind(name)
        .bind(&fingerprint)
        .bind(me)
        .bind(at)
        .bind(printer_id)
        .bind(if finished {
            PrintOutcome::Success
        } else {
            PrintOutcome::Failed
        })
        .bind(seconds.and_then(|d| i32::try_from(d).ok()))
        .bind(seconds.map(|s| at - chrono::Duration::seconds(s))),
    )
    .await?;
    for (i, t) in trays.iter().enumerate() {
        tx.run(
            q(r#"
            INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex, spool_id,
                                     printer_slot, printer_slot_label, estimated_grams)
            VALUES ($1, $2, NULL, $3, $4, $5, $6, $7, $8)
            "#)
            .bind(id)
            .bind(i as i16 + 1)
            .bind(&t.filament_type)
            .bind(&t.color_hex)
            .bind(t.spool_id)
            .bind(t.printer_slot)
            .bind(&t.label)
            .bind(t.estimated_grams.filter(|g| *g > Decimal::ZERO)),
        )
        .await?;
    }
    tx.commit().await?;
    price_power(pool, id).await?;
    super::library::link_print(pool, me, id, name).await?;
    let print = get(pool, me, id).await?;
    super::activity::print(pool, me, None, &print, "from the printer; needs its grams").await;
    Ok(Some(print))
}

/// Sets the grams a printer's own count suggests for the filaments of a
/// print it reported that still wait for theirs: `estimates` is by the
/// printer's slot. For a count that only settles a moment after the print
/// ended. Returns whether anything changed.
pub async fn estimate(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
    estimates: &std::collections::BTreeMap<i16, Decimal>,
) -> AppResult<bool> {
    let fingerprint = format!("printer:{printer_id}:{job}");
    let Some(print): Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM prints WHERE owner_id = $1 AND fingerprint = $2")
                .bind(me)
                .bind(&fingerprint),
        )
        .await?
    else {
        return Ok(false);
    };
    let waiting: Vec<(i16, OptDec)> = pool
        .all(
            q("SELECT printer_slot, estimated_grams FROM print_slots \
               WHERE print_id = $1 AND printer_slot IS NOT NULL AND grams IS NULL")
            .bind(print),
        )
        .await?;
    let mut changed = false;
    for (slot, was) in waiting {
        let was: Option<Decimal> = was.into();
        let Some(grams) = estimates.get(&slot).filter(|g| **g > Decimal::ZERO) else {
            continue;
        };
        if was == Some(*grams) {
            continue;
        }
        pool.run(
            q("UPDATE print_slots SET estimated_grams = $3 \
               WHERE print_id = $1 AND printer_slot = $2 AND grams IS NULL")
            .bind(print)
            .bind(slot)
            .bind(*grams),
        )
        .await?;
        changed = true;
    }
    Ok(changed)
}

/// Puts a slot back to pending, adding its grams back to the spool if they
/// were deducted.
pub async fn undo(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    undo_slot(pool, me, print_id, slot, false).await?;
    get(pool, me, print_id).await
}

/// Puts a slot back to pending and gives its grams back, in one
/// transaction: of two undos at the same moment only one gives them back,
/// and the other is told the slot changed. With `remove_print` the print
/// goes in the same transaction (a print logged by hand is only its slot).
async fn undo_slot(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    remove_print: bool,
) -> AppResult<Option<spools::WeightChange>> {
    let row = slot_row(pool, print_id, slot).await?;
    // The event is gone if its spool was deleted; nothing to give back then.
    let event: Option<(Uuid, Dec)> = match (row.status, row.weight_event_id) {
        (PrintSlotStatus::Logged, Some(event_id)) => {
            pool.opt(
                q("SELECT spool_id, delta_g FROM spool_weight_events WHERE id = $1").bind(event_id),
            )
            .await?
        }
        _ => None,
    };
    if let Some((spool_id, _)) = event {
        spools::require_edit(pool, me, spool_id).await?;
    }

    let mut tx = pool.begin().await?;
    // The spool's row first, then the slot's: see `spools::lock`.
    if let Some((spool_id, _)) = event {
        spools::lock(&mut tx, spool_id).await?;
    }
    // Only the slot as it was read: if another undo got here first, the
    // grams are back already and this one must not add them again.
    let released = tx
        .run(
            q(format!(
                r#"
            UPDATE print_slots SET status = 'pending', spool_id = NULL, weight_event_id = NULL,
                   {clear}
            WHERE print_id = $1 AND slot = $2 AND status = $3
              AND coalesce(weight_event_id, 0) = $4
            "#,
                clear = super::snapshots::CLEAR_SLOT
            ))
            .bind(print_id)
            .bind(slot)
            .bind(row.status.as_str())
            .bind(row.weight_event_id.unwrap_or(0)),
        )
        .await?;
    if released == 0 {
        return Err(changed());
    }
    let mut undone = None;
    // A print that took nothing (its spool was empty) has nothing to give back.
    if let Some((spool_id, delta)) = event
        && !delta.0.is_zero()
    {
        let back = spools::adjust_weight_in(
            &mut tx,
            spool_id,
            WeightAdjustment {
                kind: WeightEventKind::Correction,
                delta_g: Some(-delta.0),
                gross_reading_g: None,
                print_name: None,
                note: Some(format!("Undo print: {}", row.print_name)),
                undoes: row.weight_event_id,
                allow_empty: None,
                measured: Measured::BySlicer,
            },
        )
        .await?;
        undone = Some((spool_id, back));
    }
    if remove_print {
        tx.run(q("DELETE FROM prints WHERE id = $1").bind(print_id))
            .await?;
    }
    tx.commit().await?;
    Ok(match undone {
        Some((spool_id, event)) => Some(spools::WeightChange {
            spool: spools::get_spool(pool, me, spool_id).await?,
            event,
        }),
        None => None,
    })
}

fn already_undone() -> AppError {
    AppError::Conflict("that print was already undone; its filament is back on the spool".into())
}

/// Prints logged by hand, from a spool's card or page, rather than from
/// a slicer or printer. Undoing one removes it.
const BY_HAND: &str = "by-hand:";

/// Logs a print by hand: a print of one filament, taken from `spool_id`,
/// so it shows on the prints page with the others.
pub async fn log_by_hand(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    body: &WeightAdjustment,
) -> AppResult<spools::WeightChange> {
    let grams = match body.delta_g {
        Some(d) if d < Decimal::ZERO => -d,
        _ => {
            return Err(AppError::BadRequest(
                "a print needs a negative delta_g".into(),
            ));
        }
    };
    spools::require_edit(pool, me, spool_id).await?;
    let spool = spools::get_spool(pool, me, spool_id).await?;
    let name = body
        .print_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled print");
    let id = new_id();
    let mut tx = pool.begin().await?;
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at, finished_at)
        VALUES ($1, $2, $3, $4, $5, $5)
        "#)
        .bind(id)
        .bind(name)
        .bind(format!("{BY_HAND}{id}"))
        .bind(me)
        .bind(now()),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex)
        VALUES ($1, 1, $2, $3, $4)
        "#)
        .bind(id)
        .bind(grams)
        .bind(&spool.material_code)
        .bind(&spool.color_hex),
    )
    .await?;
    tx.commit().await?;
    let taking = Taking {
        note: body.note.as_deref().unwrap_or("Logged by hand"),
        measured: Measured::ByHand,
        allow_empty: body.allow_empty,
    };
    match log_slot(pool, me, id, 1, spool_id, taking).await {
        Ok(change) => Ok(change),
        Err(e) => {
            pool.run(q("DELETE FROM prints WHERE id = $1").bind(id))
                .await?;
            Err(e)
        }
    }
}

/// Logs a print of several filaments by hand, each taken from its own
/// spool, as one print. All or nothing: the print, its filaments and every
/// spool's weight change in one transaction, so a spool that can't give
/// (gone, view only, or one that would be used up when the request asks
/// first) leaves all of them as they were.
pub async fn log_several_by_hand(pool: &Db, me: Uuid, body: &ByHandPrint) -> AppResult<Print> {
    if body.filaments.is_empty() || body.filaments.len() > MAX_SLOTS as usize {
        return Err(AppError::BadRequest(format!(
            "A print has between 1 and {MAX_SLOTS} filaments."
        )));
    }
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::with_capacity(body.filaments.len());
    for f in &body.filaments {
        // Weights are kept to 0.01 g.
        let grams = f.grams.round_dp(2);
        if grams <= Decimal::ZERO {
            return Err(AppError::BadRequest(
                "Each filament needs the grams it used, more than 0.".into(),
            ));
        }
        if !seen.insert(f.spool_id) {
            return Err(AppError::BadRequest(
                "Pick each spool once; add its grams together.".into(),
            ));
        }
        spools::require_edit(pool, me, f.spool_id).await?;
        let spool = spools::get_spool(pool, me, f.spool_id).await?;
        rows.push((f.spool_id, grams, spool.material_code, spool.color_hex));
    }
    let name: String = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled print")
        .chars()
        .take(200)
        .collect();

    let id = new_id();
    let mut tx = pool.begin().await?;
    // Every spool's row first, in one order whatever order they were given
    // in, then the slots: see `spools::lock`.
    let mut order: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
    order.sort();
    for spool_id in order {
        spools::lock(&mut tx, spool_id).await?;
    }
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at)
        VALUES ($1, $2, $3, $4, $5)
        "#)
        .bind(id)
        .bind(&name)
        .bind(format!("{BY_HAND}{id}"))
        .bind(me)
        .bind(now()),
    )
    .await?;
    for (i, (spool_id, grams, material, color)) in rows.into_iter().enumerate() {
        let slot = (i + 1) as i16;
        tx.run(
            q(r#"
            INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex, status, spool_id)
            VALUES ($1, $2, $3, $4, $5, 'logged', $6)
            "#)
            .bind(id)
            .bind(slot)
            .bind(grams)
            .bind(material)
            .bind(color)
            .bind(spool_id),
        )
        .await?;
        let event = spools::adjust_weight_in(
            &mut tx,
            spool_id,
            WeightAdjustment {
                kind: WeightEventKind::Print,
                delta_g: Some(-grams),
                gross_reading_g: None,
                print_name: Some(name.clone()),
                note: Some("Logged by hand".into()),
                undoes: None,
                allow_empty: body.allow_empty,
                measured: Measured::ByHand,
            },
        )
        .await
        .map_err(|e| which_spool(e, spool_id))?;
        super::snapshots::slot_taken(&mut tx, id, slot, spool_id, grams, event.id).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Says which spool a refusal is about, for a print of several.
fn which_spool(e: AppError, spool_id: Uuid) -> AppError {
    match e {
        AppError::Ask {
            code,
            message,
            mut data,
        } => {
            if let Some(d) = data.as_object_mut() {
                d.insert("spool_id".into(), serde_json::json!(spool_id));
            }
            AppError::Ask {
                code,
                message,
                data,
            }
        }
        other => other,
    }
}

/// Undoes a weight event that a print logged: a print logged by hand is
/// removed (one of several filaments logged by hand goes back to waiting
/// on the Prints page), and a slicer's or printer's goes back to waiting
/// for a spool.
/// `None` when no print of yours logged that event on that spool.
pub async fn undo_event(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    event_id: i64,
) -> AppResult<Option<spools::WeightChange>> {
    let found: Option<(Uuid, i16, String)> = pool
        .opt(
            q(r#"
            SELECT ps.print_id, ps.slot, p.fingerprint
            FROM print_slots ps JOIN prints p ON p.id = ps.print_id
            WHERE ps.weight_event_id = $1 AND ps.status = 'logged' AND p.owner_id = $2
              AND ps.spool_id = $3
            "#)
            .bind(event_id)
            .bind(me)
            .bind(spool_id),
        )
        .await?;
    let Some((print_id, slot, fingerprint)) = found else {
        // A print's event that no print holds any more was undone already
        // (its filament is back), so it isn't a plain correction to make.
        let undone: bool = pool
            .scalar(
                q(r#"
                SELECT EXISTS (
                    SELECT 1 FROM spool_weight_events e
                    WHERE e.id = $1 AND e.spool_id = $2 AND e.kind = 'print'
                      AND NOT EXISTS (SELECT 1 FROM print_slots ps
                                      WHERE ps.weight_event_id = e.id AND ps.status = 'logged'))
                "#)
                .bind(event_id)
                .bind(spool_id),
            )
            .await?;
        if undone {
            return Err(already_undone());
        }
        return Ok(None);
    };
    // A print logged by hand with one filament is only that filament; with
    // several, the others stay logged, so the print stays too.
    let filaments: i64 = pool
        .scalar(q("SELECT count(*) FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let by_hand = fingerprint.starts_with(BY_HAND) && filaments <= 1;
    let change = match undo_slot(pool, me, print_id, slot, by_hand).await {
        // Another undo removed the print between finding it and here.
        Err(AppError::NotFound("print slot")) => return Err(already_undone()),
        other => other?,
    };
    Ok(match change {
        Some(change) => Some(change),
        // It took nothing (its spool was empty), so nothing came back: the
        // answer is the spool as it is, with the print's own event.
        None => match spools::weight_event(pool, event_id).await? {
            Some(event) => Some(spools::WeightChange {
                spool: spools::get_spool(pool, me, spool_id).await?,
                event,
            }),
            None => None,
        },
    })
}

/// A print never has more filaments than this.
const MAX_SLOTS: i16 = 32;

/// Adds a filament to a print by hand, for one the slicer or the printer
/// didn't report. It waits on the Prints page for its grams and spool.
pub async fn add_slot(pool: &Db, me: Uuid, print_id: Uuid) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let slots: Vec<i16> = pool
        .column(q("SELECT slot FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let next = slots.iter().copied().max().unwrap_or(0) + 1;
    if next > MAX_SLOTS {
        return Err(AppError::BadRequest(format!(
            "a print can have at most {MAX_SLOTS} filaments"
        )));
    }
    pool.run(
        q("INSERT INTO print_slots (print_id, slot, grams) VALUES ($1, $2, NULL)")
            .bind(print_id)
            .bind(next),
    )
    .await?;
    get(pool, me, print_id).await
}

/// Takes a filament that hasn't been logged off a print. A print keeps at
/// least one: the count and the removal happen in one transaction that
/// holds the print's row, so of two requests that each take one of a
/// print's last two filaments at the same moment, the second is refused.
pub async fn remove_slot(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let mut tx = pool.begin().await?;
    // Writing the print's row locks it until the transaction ends (and on
    // SQLite makes this the one writer), so the filaments counted below are
    // still the print's filaments when one of them goes.
    tx.run(q("UPDATE prints SET name = name WHERE id = $1").bind(print_id))
        .await?;
    let slots: Vec<(i16, PrintSlotStatus)> = tx
        .all(q("SELECT slot, status FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let Some((_, status)) = slots.iter().find(|(n, _)| *n == slot) else {
        return Err(AppError::NotFound("print slot"));
    };
    if *status == PrintSlotStatus::Logged {
        return Err(AppError::Conflict(
            "this filament is already logged; undo it first".into(),
        ));
    }
    if slots.len() <= 1 {
        return Err(AppError::Conflict(
            "a print needs at least one filament".into(),
        ));
    }
    // Not one that was logged at the same moment: its grams would be gone
    // from the spool with nothing left to undo.
    let removed = tx
        .run(
            q("DELETE FROM print_slots WHERE print_id = $1 AND slot = $2 AND status <> 'logged'")
                .bind(print_id)
                .bind(slot),
        )
        .await?;
    if removed == 0 {
        return Err(changed());
    }
    tx.commit().await?;
    get(pool, me, print_id).await
}

/// Removes a print, giving back the filament it took.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    get(pool, me, id).await?;
    let slots: Vec<i16> = pool
        .column(
            q("SELECT slot FROM print_slots WHERE print_id = $1 AND status = 'logged'").bind(id),
        )
        .await?;
    for slot in slots {
        undo_slot(pool, me, id, slot, false).await?;
    }
    let n = pool
        .run(q("DELETE FROM prints WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("print"));
    }
    Ok(())
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Print> {
    let mut found = load(
        pool,
        me,
        &Which {
            id: Some(id),
            ..Which::default()
        },
        1,
    )
    .await?;
    found.pop().ok_or(AppError::NotFound("print"))
}

/// The most prints one page returns.
pub const MAX_PAGE: i64 = 500;
/// How many a page holds when the request doesn't say.
pub const DEFAULT_PAGE: i64 = 50;

/// The newest prints first, without a cursor: for callers inside Rollcall
/// that want only the first page.
pub async fn list(pool: &Db, me: Uuid, f: &PrintFilter) -> AppResult<Vec<Print>> {
    Ok(page(pool, me, f, None).await?.items)
}

/// `GET /api/prints`: a page of your prints, newest first, with the cursor
/// for the next one and how many match in all. The order is when each was
/// printed, then its id, so a cursor is the two of the last print shown.
pub async fn page(
    pool: &Db,
    me: Uuid,
    f: &PrintFilter,
    cursor: Option<&str>,
) -> AppResult<Page<Print>> {
    drop_old_slices(pool, me).await?;
    let limit = super::page::size(f.limit, DEFAULT_PAGE, MAX_PAGE);
    let after = match cursor.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(super::page::parse_time_id(c)?),
        None => None,
    };
    let which = Which {
        id: None,
        pending: f.pending,
        project: f.project_id,
        model: f.model_id,
        after,
    };
    // One more than the page, to learn whether another follows.
    let mut items = load(pool, me, &which, limit + 1).await?;
    let more = super::page::cut(&mut items, limit);
    let next_cursor = match (more, items.last()) {
        (true, Some(last)) => Some(super::page::time_id(
            last.finished_at.unwrap_or(last.created_at),
            last.id,
        )),
        _ => None,
    };
    let total: i64 = pool
        .scalar(
            q(format!("SELECT count(*) FROM prints p WHERE {WHICH}"))
                .bind(None::<Uuid>)
                .bind(which.pending)
                .bind(me)
                .bind(which.project)
                .bind(which.model),
        )
        .await?;
    Ok(Page {
        items,
        next_cursor,
        total: Some(total),
    })
}

#[derive(sqlx::FromRow)]
struct PrintRow {
    id: Uuid,
    name: String,
    slicer: Option<String>,
    printer_preset: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
    started_at: Option<chrono::DateTime<chrono::Utc>>,
    finished_at: Option<chrono::DateTime<chrono::Utc>>,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
    project_id: Option<Uuid>,
    project_name: Option<String>,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    outcome: PrintOutcome,
    duration_s: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    power_wh: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    power_cost: Option<Decimal>,
    power_currency: Option<String>,
    awaiting_print: bool,
}

#[derive(sqlx::FromRow)]
struct SlotJoin {
    print_id: Uuid,
    slot: i16,
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    profile_name: Option<String>,
    filament_type: Option<String>,
    color_hex: Option<String>,
    status: PrintSlotStatus,
    spool_id: Option<Uuid>,
    weight_event_id: Option<i64>,
    printer_slot: Option<i16>,
    printer_slot_label: Option<String>,
    #[sqlx(try_from = "OptDec")]
    estimated_grams: Option<Decimal>,
    profile_filament_id: Option<Uuid>,
    label_code: Option<String>,
    brand_name: Option<String>,
    material_code: Option<String>,
    product_name: Option<String>,
    color_name: Option<String>,
    spool_color_hex: Option<String>,
    #[sqlx(try_from = "OptDec")]
    remaining_weight_g: Option<Decimal>,
    spool_currency: Option<String>,
    // What the filament was and cost when it was taken.
    used_filament_id: Option<Uuid>,
    used_brand: Option<String>,
    used_material: Option<String>,
    used_color: Option<String>,
    used_hex: Option<String>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
    currency: Option<String>,
}

/// Which prints [`load`] reads.
#[derive(Default)]
struct Which {
    id: Option<Uuid>,
    pending: bool,
    project: Option<Uuid>,
    model: Option<Uuid>,
    /// Only prints after this one in the list's order: printed before
    /// this time, or at it with a smaller id.
    after: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
}

/// The filter of [`Which`], for the `prints` table as `p`: `$1` the id,
/// `$2` pending, `$3` the owner, `$4` the project, `$5` the model.
const WHICH: &str = r#"
        p.owner_id = $3 AND ($1 IS NULL OR p.id = $1)
          AND ($4 IS NULL OR p.project_id = $4)
          AND ($5 IS NULL OR p.model_id = $5)
          AND (NOT $2 OR (NOT p.awaiting_print
                          AND EXISTS (SELECT 1 FROM print_slots ps
                                      WHERE ps.print_id = p.id AND ps.status = 'pending')))
"#;

async fn load(pool: &Db, me: Uuid, which: &Which, limit: i64) -> AppResult<Vec<Print>> {
    let prints: Vec<PrintRow> = pool
        .all(
            q(format!(
                r#"
        SELECT p.id, p.name, p.slicer, p.printer_preset, p.created_at, p.started_at,
               p.finished_at, p.printer_id,
               pr.name AS printer_name, p.project_id, pj.name AS project_name, p.model_id,
               md.name AS model_name, p.outcome, p.duration_s, p.power_wh, p.power_cost,
               p.power_currency, p.awaiting_print
        FROM prints p
        LEFT JOIN printers pr ON pr.id = p.printer_id
        LEFT JOIN projects pj ON pj.id = p.project_id
        LEFT JOIN models md ON md.id = p.model_id
        WHERE {WHICH}
          AND ($6 IS NULL OR {PRINTED_AT} < $6 OR ({PRINTED_AT} = $6 AND p.id < $7))
        ORDER BY {PRINTED_AT} DESC, p.id DESC
        LIMIT $8
        "#
            ))
            .bind(which.id)
            .bind(which.pending)
            .bind(me)
            .bind(which.project)
            .bind(which.model)
            .bind(which.after.map(|a| a.0))
            .bind(which.after.map(|a| a.1))
            .bind(limit),
        )
        .await?;
    if prints.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders: Vec<String> = (0..prints.len()).map(|i| format!("${}", i + 2)).collect();
    let mut query = q(format!(
        r#"
        SELECT ps.print_id, ps.slot, ps.grams, ps.profile_name, ps.filament_type, ps.color_hex,
               ps.status, ps.spool_id, ps.weight_event_id,
               ps.printer_slot, ps.printer_slot_label, ps.estimated_grams,
               COALESCE(spc.filament_id, spa.filament_id) AS profile_filament_id,
               s.label_code, b.name AS brand_name, m.code AS material_code,
               f.product_name, f.color_name, f.color_hex AS spool_color_hex,
               s.remaining_weight_g, s.currency AS spool_currency,
               ps.filament_id AS used_filament_id, ps.brand_name AS used_brand,
               ps.material_code AS used_material, ps.color_name AS used_color,
               ps.spool_color_hex AS used_hex, ps.cost, ps.currency
        FROM print_slots ps
        LEFT JOIN slicer_profiles spc ON spc.name = ps.profile_name AND spc.owner_id = $1
                                     AND spc.color_hex <> '' AND spc.color_hex = ps.color_hex
        LEFT JOIN slicer_profiles spa ON spa.name = ps.profile_name AND spa.owner_id = $1
                                     AND spa.color_hex = ''
        LEFT JOIN spools s    ON s.id = ps.spool_id
        LEFT JOIN filaments f ON f.id = s.filament_id
        LEFT JOIN brands b    ON b.id = f.brand_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE ps.print_id IN ({})
        ORDER BY ps.slot
        "#,
        placeholders.join(", ")
    ))
    .bind(me);
    for p in &prints {
        query = query.bind(p.id);
    }
    let rows: Vec<SlotJoin> = pool.all(query).await?;
    let mut slots: HashMap<Uuid, Vec<PrintSlot>> = HashMap::new();
    for r in rows {
        // To the cent for showing; totals add the kept amounts up first.
        let cost = r.cost.map(|c| c.round_dp(2));
        let currency = r.currency.map(|c| c.trim().to_string());
        let spool = match (
            r.brand_name,
            r.material_code,
            r.color_name,
            r.remaining_weight_g,
        ) {
            (Some(brand_name), Some(material_code), Some(color_name), Some(remaining)) => {
                Some(PrintSpool {
                    label_code: r.label_code,
                    brand_name,
                    material_code,
                    product_name: r.product_name,
                    color_name,
                    color_hex: r.spool_color_hex,
                    remaining_weight_g: remaining,
                    cost,
                    currency: currency
                        .clone()
                        .or(r.spool_currency.map(|c| c.trim().to_string()))
                        .unwrap_or_else(|| "USD".into()),
                })
            }
            _ => None,
        };
        let used = match (r.used_brand, r.used_material, r.used_color) {
            (Some(brand_name), Some(material_code), Some(color_name)) => Some(UsedFilament {
                brand_name,
                material_code,
                color_name,
                color_hex: r.used_hex,
            }),
            _ => None,
        };
        slots.entry(r.print_id).or_default().push(PrintSlot {
            print_id: r.print_id,
            slot: r.slot,
            grams: r.grams,
            profile_name: r.profile_name,
            filament_type: r.filament_type,
            color_hex: r.color_hex,
            status: r.status,
            spool_id: r.spool_id,
            weight_event_id: r.weight_event_id,
            printer_slot: r.printer_slot,
            printer_slot_label: r.printer_slot_label,
            estimated_grams: r.estimated_grams,
            profile_filament_id: r.profile_filament_id,
            spool,
            filament_id: r.used_filament_id,
            used,
            cost,
            currency,
        });
    }
    Ok(prints
        .into_iter()
        .map(|p| Print {
            slots: slots.remove(&p.id).unwrap_or_default(),
            id: p.id,
            name: p.name,
            slicer: p.slicer,
            printer_preset: p.printer_preset,
            created_at: p.created_at,
            started_at: p.started_at,
            finished_at: p.finished_at,
            awaiting_print: p.awaiting_print,
            printer_id: p.printer_id,
            printer_name: p.printer_name,
            project_id: p.project_id,
            project_name: p.project_name,
            model_id: p.model_id,
            model_name: p.model_name,
            outcome: p.outcome,
            duration_s: p.duration_s,
            power_cost: p.power_cost.map(|c| c.round_dp(2)),
            power_currency: p
                .power_cost
                .and(p.power_currency)
                .map(|c| c.trim().to_string()),
            power_wh: p.power_wh.map(|w| w.round_dp(1)),
        })
        .collect())
}

/// Records that a slicer preset is this filament (on export from Rollcall).
pub async fn save_profile(pool: &Db, me: Uuid, p: &SlicerProfile) -> AppResult<SlicerProfile> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name must not be empty".into()));
    }
    super::filaments::access(pool, me, p.filament_id).await?;
    let sql = upsert(
        pool.backend(),
        "INSERT INTO slicer_profiles (name, color_hex, filament_id, owner_id, updated_at) \
         VALUES ($1, '', $2, $3, $4)",
        "owner_id, name, color_hex",
        &["filament_id", "updated_at"],
    );
    pool.run(q(sql).bind(name).bind(p.filament_id).bind(me).bind(now()))
        .await?;
    Ok(SlicerProfile {
        name: name.to_string(),
        color_hex: String::new(),
        filament_id: p.filament_id,
    })
}

pub async fn profiles(
    pool: &Db,
    me: Uuid,
    filament_id: Option<Uuid>,
) -> AppResult<Vec<SlicerProfile>> {
    Ok(pool
        .all(
            q(r#"
        SELECT name, color_hex, filament_id FROM slicer_profiles
        WHERE owner_id = $2 AND ($1 IS NULL OR filament_id = $1)
        ORDER BY name, color_hex
        "#)
            .bind(filament_id)
            .bind(me),
        )
        .await?)
}

pub async fn delete_profile(pool: &Db, me: Uuid, name: &str) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM slicer_profiles WHERE name = $1 AND owner_id = $2")
                .bind(name)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("slicer profile"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn temp_names() {
        assert!(super::temp_name(".46884.0"));
        assert!(!super::temp_name("90160"));
        assert!(!super::temp_name("Santa Puzzle_Santa Base"));
        assert!(!super::temp_name("..."));
    }

    #[test]
    fn same_color() {
        use super::same_color;
        assert!(same_color("#00AE42", "#00ae42"));
        assert!(same_color("#00AE42", "#05B048FF"));
        // Bambu Green and Mistletoe Green, black and charcoal: different.
        assert!(!same_color("#00AE42", "#3F8E43"));
        assert!(!same_color("#000000", "#3E3E3E"));
        assert!(!same_color("#000000", ""));
    }
}
