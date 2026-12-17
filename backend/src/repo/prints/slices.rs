//! Prints from the slicer: uploads, slices that wait until they are printed,
//! and logging a print again.

use super::{PRINTED_AT, Taking, get, log_slot, match_spool, price_power};
use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    gcode::SlicedPrint,
    models::{Print, PrintOutcome, PrintSlot, PrintSlotStatus},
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
        // Two slicer windows sending to two printers both use temporary
        // names, so for those only a slice for the same printer preset is
        // replaced.
        let waiting: Vec<(Uuid, String, Option<String>)> = pool
            .all(
                q("SELECT id, name, printer_preset FROM prints \
                   WHERE owner_id = $1 AND awaiting_print AND id <> $2")
                .bind(me)
                .bind(created.0.id),
            )
            .await?;
        let older: Vec<Uuid> = waiting
            .into_iter()
            .filter_map(|(id, n, preset)| {
                (n.to_lowercase() == name.to_lowercase()
                    || (temp_name(&n)
                        && temp_name(name)
                        && preset.as_deref().map(plain) == sliced.printer.as_deref().map(plain)))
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
pub(super) async fn drop_old_slices(pool: &Db, me: Uuid) -> AppResult<()> {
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
pub(super) fn same_job(job: &str, slice: &str) -> bool {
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

/// The words of a slicer's printer preset that name a printer model, as
/// in [`plain`]: those with both letters and digits, such as `p3c` in
/// "Bambu Lab P3C 0.4 nozzle" or `mk4s` in "Original Prusa MK4S".
fn model_words(preset: &str) -> Vec<String> {
    preset
        .split(|c: char| c.is_whitespace() || c == '_')
        .map(plain)
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(char::is_alphabetic))
        .collect()
}

/// How well a slice's printer preset fits a printer, by the model it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// It names another printer's model: never this printer's print.
    No,
    /// Nothing to tell by.
    Maybe,
    /// It names this printer's model (or a word of its name).
    Yes,
}

/// `printer` is the reporting printer's model and name; `others` those of
/// your other printers.
fn fit(preset: Option<&str>, printer: &[String], others: &[String]) -> Fit {
    let words = model_words(preset.unwrap_or(""));
    let names = |of: &[String], w: &str| of.iter().any(|t| plain(t).contains(w));
    if words.is_empty() {
        Fit::Maybe
    } else if words.iter().any(|w| names(printer, w)) {
        Fit::Yes
    } else if words.iter().any(|w| names(others, w)) {
        Fit::No
    } else {
        Fit::Maybe
    }
}

/// Your newest slice waiting to be printed whose name matches a printer's
/// job, if any. Failing that, your newest slice of the last day under a
/// temporary file name, which can't be matched by name: it takes the job's
/// name. A temp-named slice whose printer preset names another of your
/// printers is left for that one, and one naming this printer goes first,
/// so two slicer windows sending to two printers don't swap prints.
pub(super) async fn waiting_slice(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job_name: &str,
) -> AppResult<Option<Uuid>> {
    drop_old_slices(pool, me).await?;
    let Some((id, temp)) = find_waiting(pool, me, printer_id, job_name).await? else {
        return Ok(None);
    };
    if temp && !job_name.trim().is_empty() {
        pool.run(
            q("UPDATE prints SET name = $2 WHERE id = $1")
                .bind(id)
                .bind(job_name.trim()),
        )
        .await?;
    }
    Ok(Some(id))
}

/// The slice waiting for a job, as [`waiting_slice`] picks it, and whether
/// it has a temporary name. Changes nothing.
async fn find_waiting(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job_name: &str,
) -> AppResult<Option<(Uuid, bool)>> {
    let waiting: Vec<(Uuid, String, Option<String>, chrono::DateTime<chrono::Utc>)> = pool
        .all(
            q("SELECT id, name, printer_preset, created_at FROM prints \
                 WHERE owner_id = $1 AND awaiting_print ORDER BY created_at DESC")
            .bind(me),
        )
        .await?;
    if let Some((id, ..)) = waiting.iter().find(|(_, n, ..)| same_job(job_name, n)) {
        return Ok(Some((*id, false)));
    }
    let since = now() - chrono::Duration::hours(TEMP_HOURS);
    let temps: Vec<_> = waiting
        .iter()
        .filter(|(_, n, _, at)| temp_name(n) && *at >= since)
        .collect();
    if temps.is_empty() {
        return Ok(None);
    }
    let printers: Vec<(Uuid, String, Option<String>)> = pool
        .all(q("SELECT id, name, model FROM printers WHERE owner_id = $1").bind(me))
        .await?;
    let (mut this, mut others) = (Vec::new(), Vec::new());
    for (id, name, model) in printers {
        let to = if id == printer_id {
            &mut this
        } else {
            &mut others
        };
        to.push(name);
        to.extend(model);
    }
    // Newest first among the best fits; `max_by_key` keeps the last of
    // equals, so look from the oldest.
    let Some((id, ..)) = temps
        .iter()
        .rev()
        .map(|t| (t, fit(t.2.as_deref(), &this, &others)))
        .filter(|(_, f)| *f != Fit::No)
        .max_by_key(|(_, f)| *f)
        .map(|(t, _)| *t)
    else {
        return Ok(None);
    };
    Ok(Some((*id, true)))
}

/// Whether the slicer script has this print: a slice waiting for it on
/// this printer, as [`waiting_slice`] would take it, or one logged as
/// printed straight away in the last day. Changes nothing.
pub async fn slicer_has(pool: &Db, me: Uuid, printer_id: Uuid, job_name: &str) -> AppResult<bool> {
    if find_waiting(pool, me, printer_id, job_name)
        .await?
        .is_some()
    {
        return Ok(true);
    }
    let recent: Vec<String> = pool
        .column(
            q(format!(
                "SELECT p.name FROM prints p WHERE p.owner_id = $1 AND p.printer_id IS NULL \
                 AND NOT p.awaiting_print AND p.fingerprint NOT LIKE 'by-hand:%' \
                 AND {PRINTED_AT} > $2"
            ))
            .bind(me)
            .bind(now() - chrono::Duration::hours(TEMP_HOURS)),
        )
        .await?;
    Ok(recent.iter().any(|n| same_job(job_name, n)))
}

/// Takes off a waiting slice's grams what the objects skipped while it
/// printed didn't use (see [`crate::connect::without_skipped`]), as it's
/// marked printed: `skipped` has the percent each was skipped at, and
/// `end` is 100 for a print that finished or where it stopped. The grams
/// go by the slice's count of objects (not the pieces you set, which may
/// count pairs and are left as they are); without one, only how many were
/// skipped is noted.
async fn take_off_skipped(tx: &mut Tx, print: &Print, skipped: &[u8], end: u8) -> AppResult<()> {
    if skipped.is_empty() {
        return Ok(());
    }
    let slots: Vec<crate::gcode::SlotUsage> = print
        .slots
        .iter()
        .filter(|s| s.status == PrintSlotStatus::Pending)
        .filter_map(|s| {
            Some(crate::gcode::SlotUsage {
                slot: s.slot,
                grams: s.grams?,
                profile: None,
                filament_type: None,
                color_hex: None,
            })
        })
        .collect();
    let full = SlicedPrint {
        slots,
        objects: print.objects,
        ..Default::default()
    };
    let used = crate::connect::without_skipped(&full, full.clone(), skipped, end);
    for s in &full.slots {
        match used.slots.iter().find(|u| u.slot == s.slot) {
            Some(u) if u.grams != s.grams => {
                tx.run(
                    q("UPDATE print_slots SET grams = $3 \
                       WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
                    .bind(print.id)
                    .bind(s.slot)
                    .bind(u.grams),
                )
                .await?;
            }
            Some(_) => {}
            // All of it skipped: none of that filament was used.
            None => {
                tx.run(
                    q("UPDATE print_slots SET status = 'skipped' \
                       WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
                    .bind(print.id)
                    .bind(s.slot),
                )
                .await?;
            }
        }
    }
    tx.run(
        q(
            "UPDATE prints SET objects = $2, objects_skipped = $3, skipped_grams = $4, \
           skipped_at = $5 WHERE id = $1",
        )
        .bind(print.id)
        .bind(used.objects)
        .bind(used.objects_skipped)
        .bind(used.skipped_grams)
        .bind(used.skipped_at.map(i32::from)),
    )
    .await?;
    Ok(())
}

/// Marks a waiting slice printed, now: each slot takes its grams from the
/// spool in `spools`, else the one its slicer preset is known to be, else
/// waits for a spool on the Prints page. `printer` is the printer that
/// reported it, with its job (so that job isn't logged twice). `skips` is
/// the percent each object skipped while it printed was skipped at, and
/// where it ended (100 when it finished): see [`take_off_skipped`].
pub async fn printed(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    printer: Option<(Uuid, &str)>,
    spools: &HashMap<i16, Uuid>,
    finished: bool,
    (skipped, end): (&[u8], u8),
) -> AppResult<Print> {
    let print = get(pool, me, id).await?;
    if !print.awaiting_print {
        return Err(AppError::Conflict(format!(
            "{} is already printed",
            print.name
        )));
    }
    let seconds = match printer {
        Some((printer_id, _)) => crate::repo::connections::job_seconds(pool, printer_id).await?,
        None => None,
    };
    // It finished now. A printer that Rollcall saw start it says when that
    // was; marked printed by hand, the start isn't known. When the slice
    // was made (`created_at`) stays as it is.
    let finished_at = now();
    let started_at = seconds.map(|s| finished_at - chrono::Duration::seconds(s));
    // Only one caller gets to confirm it: a printer's report and a tap on
    // Printed it at the same moment mustn't both take the filament. The
    // skipped objects come off in the same transaction, so they come off
    // once: a report tried again after a failure finds it printed.
    let mut tx = pool.begin_write().await?;
    let confirmed = tx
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
    take_off_skipped(&mut tx, &print, skipped, end).await?;
    tx.commit().await?;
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
    crate::repo::activity::print(pool, me, by, &print, &from).await;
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
    let printer: Option<Uuid> = pool
        .scalar_opt::<Option<Uuid>>(q("SELECT printer_id FROM prints WHERE id = $1").bind(id))
        .await?
        .flatten();
    for (slot, profile, color) in slots {
        let spool = match (spools.get(&slot), &profile) {
            (Some(id), _) => Some(*id),
            (None, Some(profile)) => {
                match_spool(pool, me, profile, color.as_deref(), printer).await?
            }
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert(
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
    crate::repo::settings::lock_account(&mut tx, me).await?;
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
                            finished_at, objects, objects_skipped, skipped_grams, skipped_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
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
        .bind(finished_at)
        .bind(
            sliced
                .objects
                .filter(|n| (1..=crate::repo::orders::MAX_QUANTITY).contains(n)),
        )
        .bind(sliced.objects_skipped.max(0))
        .bind(
            sliced
                .skipped_grams
                .map(|g| g.max(Decimal::ZERO).round_dp(2)),
        )
        .bind(sliced.skipped_at.map(|p| i32::from(p.min(100)))),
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
    crate::repo::library::link_print(pool, me, id, name).await?;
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
        // The same plate again, with the same objects skipped.
        objects: old.objects,
        objects_skipped: old.objects_skipped,
        skipped_grams: old.skipped_grams,
        skipped_at: old.skipped_at.and_then(|p| u8::try_from(p).ok()),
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
        q("UPDATE prints SET project_id = coalesce($2, project_id), model_id = coalesce($3, model_id), pieces = $4 WHERE id = $1")
            .bind(new.id)
            .bind(old.project_id)
            .bind(old.model_id)
            // The pieces you set for the plate, like its project.
            .bind(old.pieces),
    )
    .await?;
    get(pool, me, new.id).await
}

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
    fn a_preset_fits_the_printer_it_names() {
        use super::{Fit, fit};
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (x2d, p3c) = (s(&["X2D-1"]), s(&["Desk", "P3C"]));
        let preset = Some("Bambu Lab P3C 0.4 nozzle");
        assert_eq!(fit(preset, &x2d, &p3c), Fit::No);
        assert_eq!(fit(preset, &p3c, &x2d), Fit::Yes);
        // Nothing to tell by: no preset, or no printer named for its model.
        assert_eq!(fit(None, &x2d, &p3c), Fit::Maybe);
        assert_eq!(fit(preset, &s(&["Garage"]), &s(&["Office"])), Fit::Maybe);
        assert_eq!(
            fit(Some("Original Prusa MK4S"), &s(&["mk4s"]), &[]),
            Fit::Yes
        );
    }
}
