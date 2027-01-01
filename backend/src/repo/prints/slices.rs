//! Prints from the slicer: uploads, slices that wait until they are printed,
//! and logging a print again.

use super::{PRINTED_AT, RanOuts, Taking, get, log_slot, match_spool, price_power, split};
use crate::{
    db::{Db, OptDec, Tx, new_id, now, q},
    error::{AppError, AppResult},
    gcode::SlicedPrint,
    models::{Print, PrintOutcome, PrintSlotStatus},
};
use chrono::{DateTime, Utc};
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
    create_at(pool, me, name, sliced, printed, now()).await
}

/// Records a slice that a connector kept for a while: it waits, as one from
/// [`create`] does, from when it was sliced. None when the same model was
/// sliced again since and that slice waits: this one is out of date, as it
/// would be had they come in order.
pub async fn create_late(
    pool: &Db,
    me: Uuid,
    name: &str,
    sliced: &SlicedPrint,
    at: DateTime<Utc>,
) -> AppResult<Option<Print>> {
    let since: Vec<String> = pool
        .column(
            q("SELECT name FROM prints \
               WHERE owner_id = $1 AND awaiting_print AND created_at > $2")
            .bind(me)
            .bind(at),
        )
        .await?;
    if since
        .iter()
        .any(|n| n.to_lowercase() == name.to_lowercase())
    {
        return Ok(None);
    }
    let (print, _) = create_at(pool, me, name, sliced, false, at).await?;
    Ok(Some(print))
}

async fn create_at(
    pool: &Db,
    me: Uuid,
    name: &str,
    sliced: &SlicedPrint,
    printed: bool,
    at: DateTime<Utc>,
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
        &RanOuts::new(),
        at,
    )
    .await?;
    if created.1 && !printed {
        // An earlier slice of the same name, never printed, is replaced, so
        // slicing again while you tweak a model counts once. Under the
        // slicer's temporary file names the same plate sliced again has the
        // same name (".46884.1"): a plate of a Slice all replaces only
        // itself, and the other plates wait for their prints, however long
        // the project takes to print and whatever else is sliced meanwhile.
        // One a printer is printing (see [`mark_printing`]) stays: a
        // project's plates may all have its name, and the next one is often
        // sliced while one prints.
        // A temporary name that is never printed goes after [`TEMP_HOURS`]
        // (see [`drop_old_slices`]).
        let waiting: Vec<(Uuid, String)> = pool
            .all(
                q("SELECT id, name FROM prints \
                   WHERE owner_id = $1 AND awaiting_print AND id <> $2 \
                     AND printing_on IS NULL")
                .bind(me)
                .bind(created.0.id),
            )
            .await?;
        let older: Vec<Uuid> = waiting
            .into_iter()
            .filter_map(|(id, n)| (n.to_lowercase() == name.to_lowercase()).then_some(id))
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

/// Drops your slices that waited longer than [`WAIT_DAYS`] without
/// printing, and those under a temporary name that waited longer than
/// [`TEMP_HOURS`] and aren't printing: nothing takes them any more.
pub(super) async fn drop_old_slices(pool: &Db, me: Uuid) -> AppResult<()> {
    pool.run(
        q("DELETE FROM prints WHERE owner_id = $1 AND awaiting_print AND created_at < $2")
            .bind(me)
            .bind(now() - chrono::Duration::days(WAIT_DAYS)),
    )
    .await?;
    let stale: Vec<(Uuid, String)> = pool
        .all(
            q("SELECT id, name FROM prints \
               WHERE owner_id = $1 AND awaiting_print AND created_at < $2 \
                 AND printing_on IS NULL")
            .bind(me)
            .bind(now() - chrono::Duration::hours(TEMP_HOURS)),
        )
        .await?;
    for (id, _) in stale.iter().filter(|(_, n)| temp_name(n)) {
        pool.run(q("DELETE FROM prints WHERE id = $1 AND awaiting_print").bind(*id))
            .await?;
    }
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

/// A temporary name's slicer run and plate: ".46884.2" is the slicer
/// running as process 46884, and its plate counter 2. The slicers (Bambu
/// Studio, OrcaSlicer) give each plate its counter the first time it's
/// sliced, one after another, and keep it while they run.
fn temp_parts(name: &str) -> Option<(&str, u64)> {
    if !temp_name(name) {
        return None;
    }
    let mut parts = name.trim().trim_start_matches('.').split('.');
    let run = parts.next().filter(|r| !r.is_empty())?;
    let plate = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((run, plate))
}

/// Whether two temporary names come from the same run of the slicer.
fn same_run(a: &str, b: &str) -> bool {
    matches!((temp_parts(a), temp_parts(b)), (Some((x, _)), Some((y, _))) if x == y)
}

/// What a printer's report says about the print, to tell a waiting slice
/// from another of the same run (the plates of a project): its grams in
/// all, and how long it takes. From the printer's own copy of the file
/// they're the slice's own numbers; otherwise rough (an AMS's percent left,
/// how long it really ran).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Hint {
    pub grams: Option<Decimal>,
    pub seconds: Option<i64>,
    /// From the printer's own copy of the file: a plate it matches is
    /// surely the one printed (see [`waiting_slice`]).
    pub exact: bool,
    /// The print ran whole: the earlier plates of the run of a plate it
    /// matches were skipped. One stopped part way may be printed again.
    pub whole: bool,
}

/// How far a slice is from a printer's report, 0 for the same: the mean of
/// the relative differences in grams and in time, for those both know.
fn distance(grams: Option<Decimal>, seconds: Option<i64>, hint: Hint) -> Option<f64> {
    use rust_decimal::prelude::ToPrimitive;
    let apart = |a: f64, b: f64| {
        let most = a.abs().max(b.abs());
        if most == 0.0 {
            0.0
        } else {
            (a - b).abs() / most
        }
    };
    let mut parts = Vec::new();
    if let (Some(a), Some(b)) = (grams, hint.grams) {
        parts.push(apart(a.to_f64()?, b.to_f64()?));
    }
    if let (Some(a), Some(b)) = (seconds, hint.seconds) {
        parts.push(apart(a as f64, b as f64));
    }
    (!parts.is_empty()).then(|| parts.iter().sum::<f64>() / parts.len() as f64)
}

/// The slice a report matches by content, by index, when one is clearly
/// nearest: within [`NEAR`] of the report, and at least [`CLEAR`] nearer
/// than any other. None when any can't be compared, or none stands out,
/// such as two plates alike.
fn nearest(distances: &[Option<f64>]) -> Option<usize> {
    let known: Vec<f64> = distances.iter().copied().collect::<Option<_>>()?;
    let mut order: Vec<usize> = (0..known.len()).collect();
    order.sort_by(|&a, &b| known[a].total_cmp(&known[b]));
    let best = *order.first()?;
    let clear = order
        .get(1)
        .is_none_or(|&next| known[next] - known[best] >= CLEAR);
    (known[best] <= NEAR && clear).then_some(best)
}

/// How near a slice must be to a report to be taken for it by content.
const NEAR: f64 = 0.3;
/// How much nearer than the next it must be.
const CLEAR: f64 = 0.1;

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
/// job, if any. Failing that, a slice of the last day under a temporary
/// file name, which can't be matched by name: it takes the job's name. A
/// temp-named slice whose printer preset names another of your printers is
/// left for that one, and one naming this printer goes first, so two slicer
/// windows sending to two printers don't swap prints. Of those, the one
/// `hint` clearly matches (see [`nearest`]), of any run of the slicer; else
/// the first plate of the newest run, as plates sliced together print in
/// order, but never one the printer's own file rules out. The slicer script
/// hears of every plate sliced, also one only sliced to look at, so when
/// the printer's own file picks a plate, the run's earlier plates still
/// waiting were skipped: they're dropped.
pub(super) async fn waiting_slice(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job_name: &str,
    hint: Hint,
    logged: Option<Uuid>,
) -> AppResult<Option<Uuid>> {
    drop_old_slices(pool, me).await?;
    let Some((id, temp, skipped)) =
        find_waiting(pool, me, printer_id, job_name, hint, logged).await?
    else {
        return Ok(None);
    };
    for plate in skipped {
        pool.run(q("DELETE FROM prints WHERE id = $1 AND awaiting_print").bind(plate))
            .await?;
    }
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

/// The slice waiting for a job, as [`waiting_slice`] picks it, whether it
/// has a temporary name, and the earlier plates of its run it skipped.
/// Changes nothing.
async fn find_waiting(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job_name: &str,
    hint: Hint,
    logged: Option<Uuid>,
) -> AppResult<Option<(Uuid, bool, Vec<Uuid>)>> {
    #[allow(clippy::type_complexity)]
    let waiting: Vec<(
        Uuid,
        String,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
        Option<i32>,
        OptDec,
        Option<Uuid>,
    )> = pool
        .all(
            q(
                "SELECT p.id, p.name, p.printer_preset, p.created_at, p.duration_s, \
                      (SELECT sum(s.grams) FROM print_slots s WHERE s.print_id = p.id), \
                      p.printing_on \
                 FROM prints p \
                 WHERE p.owner_id = $1 AND p.awaiting_print ORDER BY p.created_at DESC",
            )
            .bind(me),
        )
        .await?;
    // The printer's own file rules out a slice far from it: another plate,
    // maybe of the same name (a project's plates may all have its name).
    let ruled_out = |grams: OptDec, seconds: Option<i32>| {
        hint.exact && distance(grams.0, seconds.map(i64::from), hint).is_some_and(|d| d > NEAR)
    };
    // The slice this printer started (see [`mark_printing`]).
    if let Some((id, n, ..)) = waiting
        .iter()
        .find(|w| w.6 == Some(printer_id) && !ruled_out(w.5, w.4))
    {
        return Ok(Some((*id, temp_name(n), Vec::new())));
    }
    // Another printer's slice isn't this one's.
    let waiting: Vec<_> = waiting
        .into_iter()
        .filter(|w| w.6.is_none_or(|p| p == printer_id))
        .collect();
    if let Some((id, ..)) = waiting
        .iter()
        .find(|w| same_job(job_name, &w.1) && !ruled_out(w.5, w.4))
    {
        return Ok(Some((*id, false, Vec::new())));
    }
    let since = now() - chrono::Duration::hours(TEMP_HOURS);
    // A slice that was already waiting the last time this job printed,
    // and wasn't taken then, isn't this job's: a print started again from
    // the printer brings no slice of its own. (`logged` is this job's
    // print, when it is logged before its slice is looked for.)
    type At = chrono::DateTime<chrono::Utc>;
    let printed: Vec<(String, Option<At>, Option<At>, At)> = pool
        .all(
            q(
                "SELECT name, started_at, finished_at, created_at FROM prints \
               WHERE owner_id = $1 AND NOT awaiting_print AND id <> $3 \
                 AND (created_at >= $2 OR started_at >= $2 OR finished_at >= $2)",
            )
            .bind(me)
            .bind(since)
            .bind(logged.unwrap_or_default()),
        )
        .await?;
    let job = plain(job_name);
    let last_printed = printed
        .into_iter()
        .filter(|(n, ..)| !job.is_empty() && plain(n) == job)
        .map(|(_, started, finished, created)| started.or(finished).unwrap_or(created))
        .max();
    let temps: Vec<_> = waiting
        .iter()
        .filter(|(_, n, _, at, ..)| {
            temp_name(n) && *at >= since && last_printed.is_none_or(|last| *at > last)
        })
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
    // The best fits, newest first.
    let fits: Vec<_> = temps
        .iter()
        .map(|t| (*t, fit(t.2.as_deref(), &this, &others)))
        .filter(|(_, f)| *f != Fit::No)
        .collect();
    let Some(best) = fits.iter().map(|(_, f)| *f).max() else {
        return Ok(None);
    };
    let best: Vec<_> = fits
        .into_iter()
        .filter(|(_, f)| *f == best)
        .map(|(t, _)| t)
        .collect();
    // A slice the report clearly matches, of any run: the plates of a Slice
    // all that print while something else is sliced still find their own.
    let distances: Vec<_> = best
        .iter()
        .map(|t| distance(t.5.0, t.4.map(i64::from), hint))
        .collect();
    let plate = |i: usize| temp_parts(&best[i].1).map_or(0, |(_, plate)| plate);
    let matched = nearest(&distances);
    let chosen = match matched {
        Some(i) => i,
        None => {
            // Else the first plate of the newest run, of the slices the
            // report doesn't rule out. A name that isn't a run's plate is a
            // run of its own. The printer's own file rules out a slice far
            // from it: that slice is another print, so none is taken. A
            // rough report may be off, so it rules out none of them.
            let open: Vec<usize> = (0..best.len())
                .filter(|&i| distances[i].is_none_or(|d| d <= NEAR))
                .collect();
            let open = match (open.is_empty(), hint.exact) {
                (false, _) => open,
                (true, true) => return Ok(None),
                (true, false) => (0..best.len()).collect(),
            };
            let newest = &best[open[0]].1;
            open.into_iter()
                .filter(|&i| &best[i].1 == newest || same_run(&best[i].1, newest))
                .min_by_key(|&i| plate(i))
                .expect("the newest is of its own run")
        }
    };
    // The plates of its run before it, when the printer's own file picked
    // it and it printed whole: they were skipped.
    let skipped = if hint.exact && hint.whole && matched.is_some() {
        (0..best.len())
            .filter(|&i| same_run(&best[i].1, &best[chosen].1) && plate(i) < plate(chosen))
            .map(|i| best[i].0)
            .collect()
    } else {
        Vec::new()
    };
    Ok(Some((best[chosen].0, true, skipped)))
}

/// Marks the slice waiting for a job a printer started as printing there,
/// picked as [`waiting_slice`] would pick it at the end: a new slice of the
/// same name then doesn't replace it, and the job takes it when it ends
/// (see [`find_waiting`]). `file` is the printer's own copy of the plate,
/// when it shares it. `fresh` is a new job: whatever this printer had
/// marked (a job cancelled, or one that ended unseen) is let go first.
/// Without it (the printer's file read later for the same job), a mark the
/// file agrees with stays. Nothing is deleted.
pub async fn mark_printing(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job_name: &str,
    file: Option<&SlicedPrint>,
    fresh: bool,
) -> AppResult<()> {
    let hint = file.map_or_else(Hint::default, |f| Hint {
        grams: Some(f.slots.iter().map(|s| s.grams).sum()).filter(|g| *g > Decimal::ZERO),
        seconds: f.duration_s,
        exact: true,
        whole: false,
    });
    if !fresh
        && let Some((id, ..)) = find_waiting(pool, me, printer_id, job_name, hint, None).await?
    {
        let on: Option<(Option<Uuid>,)> = pool
            .opt(q("SELECT printing_on FROM prints WHERE id = $1").bind(id))
            .await?;
        if on == Some((Some(printer_id),)) {
            return Ok(());
        }
    }
    pool.run(
        q("UPDATE prints SET printing_on = NULL WHERE printing_on = $1 AND awaiting_print")
            .bind(printer_id),
    )
    .await?;
    if let Some((id, ..)) = find_waiting(pool, me, printer_id, job_name, hint, None).await? {
        pool.run(
            q("UPDATE prints SET printing_on = $2 WHERE id = $1 AND awaiting_print")
                .bind(id)
                .bind(printer_id),
        )
        .await?;
    }
    Ok(())
}

/// Whether the slicer script has this print: a slice waiting for it on
/// this printer, as [`waiting_slice`] would take it, or one logged as
/// printed straight away in the last day. Changes nothing.
pub async fn slicer_has(pool: &Db, me: Uuid, printer_id: Uuid, job_name: &str) -> AppResult<bool> {
    if find_waiting(pool, me, printer_id, job_name, Hint::default(), None)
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
#[allow(clippy::too_many_arguments)]
pub async fn printed(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    printer: Option<(Uuid, &str)>,
    spools: &HashMap<i16, Uuid>,
    finished: bool,
    (skipped, end): (&[u8], u8),
    // The filaments a spool ran out on partway.
    ran_out: &RanOuts,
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
        UPDATE prints SET awaiting_print = false, printing_on = NULL, finished_at = $2, started_at = $7,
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
    offer_splits(&mut tx, id, ran_out).await?;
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
/// or the one its slicer preset is known to be. Not from one whose spool
/// may have run out partway: that waits to be split, or to be told it
/// didn't.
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
               WHERE print_id = $1 AND status = 'pending' AND grams IS NOT NULL \
                 AND ran_out_at IS NULL ORDER BY slot")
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

/// Notes on a print's waiting filaments where their spool ran out, so they
/// wait for that to be confirmed. In the transaction that makes them
/// printed, before any of them is taken from a spool.
async fn offer_splits(tx: &mut Tx, id: Uuid, ran_out: &RanOuts) -> AppResult<()> {
    for (slot, r) in ran_out {
        tx.run(
            q(
                "UPDATE print_slots SET ran_out_at = $3, ran_out_again_at = $4, \
                      ran_out_spool_id = $5, spool_id = $6 \
               WHERE print_id = $1 AND slot = $2 AND status = 'pending'",
            )
            .bind(id)
            .bind(*slot)
            .bind(r.percent)
            .bind(r.again)
            .bind(r.spool_id)
            .bind(r.finished_spool_id),
        )
        .await?;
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
    // The filaments a spool ran out on partway.
    ran_out: &RanOuts,
    // When it was sliced or printed: now, but for a slice that came late.
    at: DateTime<Utc>,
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
    offer_splits(&mut tx, id, ran_out).await?;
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
/// spool wasn't picked waits for one again, and one split because a spool
/// ran out is whole again, from the spool that finished it. It keeps the project and
/// printer, and counts as a success.
pub async fn again(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Print> {
    let old = get(pool, me, id).await?;
    let slots = split::whole(&old.slots, |s| {
        s.status != PrintSlotStatus::Skipped && s.grams.is_some()
    });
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
    // One that waits to be split never had its spool picked.
    let spools: HashMap<i16, Uuid> = slots
        .iter()
        .filter(|s| s.ran_out_at.is_none())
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
        &RanOuts::new(),
        now(),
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
    fn a_temp_name_has_its_run_and_plate() {
        use super::{same_run, temp_parts};
        assert_eq!(temp_parts(".46884.2"), Some(("46884", 2)));
        assert_eq!(temp_parts(" .46884.0 "), Some(("46884", 0)));
        // Not a run's plate: one part, three parts, or not a temp name.
        assert_eq!(temp_parts(".46884"), None);
        assert_eq!(temp_parts(".1.2.3"), None);
        assert_eq!(temp_parts("..2"), None);
        assert_eq!(temp_parts("Benchy_plate_1"), None);
        assert!(same_run(".46884.0", ".46884.3"));
        assert!(!same_run(".46884.0", ".46885.0"));
        assert!(!same_run(".46884", ".46884"));
    }

    #[test]
    fn a_report_picks_a_plate_only_when_it_clearly_fits() {
        use super::{Hint, distance, nearest};
        use rust_decimal::Decimal;
        let g = |v: i64| Some(Decimal::from(v));
        let hint = Hint {
            grams: g(40),
            seconds: Some(3600),
            ..Hint::default()
        };
        assert_eq!(distance(g(40), Some(3600), hint), Some(0.0));
        assert_eq!(distance(g(20), None, hint), Some(0.5));
        // Half off in grams, the same time: a quarter in all.
        assert_eq!(distance(g(20), Some(3600), hint), Some(0.25));
        assert_eq!(distance(g(40), Some(3600), Hint::default()), None);
        assert_eq!(
            distance(
                g(0),
                None,
                Hint {
                    grams: g(0),
                    seconds: None,
                    ..Hint::default()
                }
            ),
            Some(0.0)
        );

        // Plates of 12 g, 41 g and 80 g: the report of 40 g is the second.
        assert_eq!(nearest(&[Some(0.7), Some(0.025), Some(0.5)]), Some(1));
        // Two plates alike: neither, and plate order decides.
        assert_eq!(nearest(&[Some(0.05), Some(0.1)]), None);
        // None near enough.
        assert_eq!(nearest(&[Some(0.4), Some(0.9)]), None);
        // One that can't be compared: by order.
        assert_eq!(nearest(&[Some(0.0), None]), None);
        assert_eq!(nearest(&[Some(0.1)]), Some(0));
        assert_eq!(nearest(&[]), None);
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
