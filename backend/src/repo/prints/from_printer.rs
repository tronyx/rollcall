//! Prints a connected printer reports: with their grams, or waiting for them.

use super::{
    PRINTED_AT, get, insert, price_power, printed, same_job, slices::Hint, split, waiting_slice,
};
use crate::{
    db::{Db, OptDec, new_id, now, q},
    error::AppResult,
    gcode::SlicedPrint,
    models::{Print, PrintOutcome},
};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Where a spool ran out during a print, as a printer's reports show it: to
/// be confirmed on the Prints page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RanOut {
    /// The percent of the print it was at, 1 to 99.
    pub percent: i16,
    /// The percent the spool put in then ran out at too, when it did.
    pub again: Option<i16>,
    /// The spool that ran out and the one that finished the print. None
    /// when that isn't known, and then it is asked for.
    pub spool_id: Option<Uuid>,
    pub finished_spool_id: Option<Uuid>,
}

/// By the print's filament. These take nothing from a spool until the
/// split is confirmed.
pub type RanOuts = BTreeMap<i16, RanOut>;

/// Records a print a connected printer finished (or stopped). `spools` has
/// the spool for each slot the printer said it fed from; the other slots
/// are matched by slicer preset, as for an upload. `job` is the printer's
/// own id for the print, so the same print is never logged twice. A print
/// that stopped early is marked failed. `sliced` is what it used; `plate`
/// is the whole plate, as the printer's copy of the file has it.
#[allow(clippy::too_many_arguments)]
pub async fn create_from_printer(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
    name: &str,
    sliced: &SlicedPrint,
    plate: &SlicedPrint,
    spools: &HashMap<i16, Uuid>,
    finished: bool,
    ran_out: &RanOuts,
) -> AppResult<(Print, bool)> {
    let fingerprint = format!("printer:{printer_id}:{job}");
    let outcome = if finished {
        PrintOutcome::Success
    } else {
        PrintOutcome::Failed
    };
    // The printer's own copy of the file says which of a run's plates this
    // is, by the whole plate's grams and time, however far it got.
    let hint = Hint {
        grams: Some(plate.slots.iter().map(|s| s.grams).sum()).filter(|g| *g > Decimal::ZERO),
        seconds: plate.duration_s,
        exact: true,
        whole: finished && sliced.objects_skipped == 0,
    };
    // How long it really ran beats the slicer's estimate, unless a finished
    // print took under half of it: Rollcall only saw it partway through.
    let mut sliced = sliced.clone();
    let mut ran = None;
    if let Some(s) = crate::repo::connections::job_seconds(pool, printer_id).await?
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
        ran_out,
        now(),
    )
    .await?;
    if created.1 {
        // The printer read its own file, so its record wins over a slice of
        // the same print waiting here. Taken away once the record is there,
        // and only then: asked again for the same job (a printer connection
        // tries again after a failure), no other slice goes.
        if let Some(slice) =
            waiting_slice(pool, me, printer_id, name, hint, Some(created.0.id)).await?
        {
            pool.run(q("DELETE FROM prints WHERE id = $1").bind(slice))
                .await?;
        }
        let from = match &created.0.printer_name {
            Some(n) => format!("from {n}"),
            None => "from the printer".into(),
        };
        crate::repo::activity::print(pool, me, None, &created.0, &from).await;
    }
    Ok(created)
}

/// The runs of one printer job already logged, oldest first, as (run key,
/// print). A job printed again from the printer ("Print again": the same
/// task and name) is a new run: the first run's key is the job's key, the
/// next ones add "#2", "#3" and so on, so each is a print of its own.
pub async fn runs(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
) -> AppResult<Vec<(String, Uuid)>> {
    let mut out = Vec::new();
    for n in 1.. {
        let run = if n == 1 {
            job.to_string()
        } else {
            format!("{job}#{n}")
        };
        let id: Option<Uuid> = pool
            .scalar_opt(
                q("SELECT id FROM prints WHERE owner_id = $1 AND fingerprint = $2")
                    .bind(me)
                    .bind(format!("printer:{printer_id}:{run}")),
            )
            .await?;
        match id {
            Some(id) => out.push((run, id)),
            None => break,
        }
    }
    Ok(out)
}

/// The key for a new run of `job`, after the `runs` already logged.
pub fn next_run(job: &str, runs: &[(String, Uuid)]) -> String {
    if runs.is_empty() {
        job.to_string()
    } else {
        format!("{job}#{}", runs.len() + 1)
    }
}

/// The job name in a print's Bambu Lab printer fingerprint:
/// `printer:{id}:task:{task}:{name}`, or `printer:{id}:{name}@{start}` for a
/// print with no task (one sent over the network only), with `#2` and so on
/// for a later run.
fn job_name(fingerprint: &str, printer_id: Uuid) -> Option<&str> {
    let key = fingerprint.strip_prefix(&format!("printer:{printer_id}:"))?;
    let key = match key.rsplit_once('#') {
        Some((k, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => k,
        _ => key,
    };
    match key.strip_prefix("task:") {
        Some(rest) => Some(rest.split_once(':')?.1),
        None => Some(key.rsplit_once('@')?.0),
    }
}

/// Earlier prints of a job of the same name on this printer, oldest first,
/// for a reprint that isn't the same job to the printer: one sent again
/// from the slicer or started from the printer's own list gets a new task,
/// or, with no task, a new start time. Matched by the job's name as the printer reported it, so a print
/// that was renamed still counts, and a longer or shorter name doesn't.
pub async fn same_name_runs(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    name: &str,
) -> AppResult<Vec<(String, Uuid)>> {
    if name.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(String, Uuid)> = pool
        .all(
            q(format!(
                "SELECT p.fingerprint, p.id FROM prints p \
                 WHERE p.owner_id = $1 AND p.printer_id = $2 AND p.fingerprint LIKE $3 \
                 ORDER BY {PRINTED_AT} DESC LIMIT 200"
            ))
            .bind(me)
            .bind(printer_id)
            .bind(format!("printer:{printer_id}:%")),
        )
        .await?;
    let mut out: Vec<(String, Uuid)> = rows
        .into_iter()
        .filter(|(f, _)| job_name(f, printer_id) == Some(name))
        .collect();
    out.reverse();
    Ok(out)
}

/// What a job printed again took, from the last of its runs that printed to
/// the end with all its grams known: a reprint is the same file, so when the
/// printer doesn't share the file, its grams are those.
pub async fn reprint_of(
    pool: &Db,
    me: Uuid,
    runs: &[(String, Uuid)],
) -> AppResult<Option<SlicedPrint>> {
    for (_, id) in runs.iter().rev() {
        let print = super::get(pool, me, *id).await?;
        // A run with objects skipped took less than the file does.
        if print.outcome != PrintOutcome::Success
            || print.slots.is_empty()
            || print.objects_skipped > 0
        {
            continue;
        }
        // The file has one filament where a spool ran out and another
        // finished it.
        let slots: Option<Vec<_>> = split::whole(&print.slots, |_| true)
            .iter()
            .map(|s| {
                Some(crate::gcode::SlotUsage {
                    slot: s.slot,
                    grams: s.grams?,
                    profile: s.profile_name.clone(),
                    filament_type: s.filament_type.clone(),
                    color_hex: s.color_hex.clone(),
                })
            })
            .collect();
        if let Some(slots) = slots {
            return Ok(Some(SlicedPrint {
                slicer: print.slicer.clone(),
                printer: print.printer_preset.clone(),
                slots,
                duration_s: print.duration_s.map(i64::from),
                objects: print.objects,
                ..Default::default()
            }));
        }
    }
    Ok(None)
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
    /// The spool in it ran out partway.
    pub ran_out: Option<RanOut>,
}

/// Logs a print a connected printer finished whose file couldn't be read:
/// each slot it fed from waits for its grams on the Prints page, with the
/// spool that was in it picked. Returns None when the slicer script already
/// logged a print of that name in the last day, so it isn't counted twice.
/// `skips` is the percent each object skipped while it printed was skipped
/// at, and where it ended (100 when it finished). `ran_out` says which
/// filaments of a slice waiting for this print a spool ran out on.
#[allow(clippy::too_many_arguments)]
pub async fn create_needing_grams(
    pool: &Db,
    me: Uuid,
    printer_id: Uuid,
    job: &str,
    name: &str,
    trays: &[UsedTray],
    finished: bool,
    (skipped, end): (&[u8], u8),
    ran_out: &(dyn Fn(&SlicedPrint) -> RanOuts + Sync),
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
    // Which of a run's plates it is shows, roughly, in the grams the
    // printer counted its trays lose (an AMS's percent left), once it
    // printed whole: from every tray it fed from. How long it ran isn't
    // asked: that has heating and calibration in it, and misses what
    // Rollcall didn't see.
    let hint = Hint {
        grams: trays
            .iter()
            .map(|t| t.estimated_grams)
            .sum::<Option<Decimal>>()
            .filter(|_| finished && skipped.is_empty() && !trays.is_empty()),
        seconds: None,
        exact: false,
        whole: finished && skipped.is_empty(),
    };
    if let Some(slice) = waiting_slice(pool, me, printer_id, name, hint, None).await? {
        let print = get(pool, me, slice).await?;
        // With one filament, the tray it fed from is its spool.
        let mut spools = HashMap::new();
        if let ([slot], [tray]) = (print.slots.as_slice(), trays)
            && let Some(spool) = tray.spool_id
        {
            spools.insert(slot.slot, spool);
        }
        let sliced = SlicedPrint {
            slots: print
                .slots
                .iter()
                .map(|s| crate::gcode::SlotUsage {
                    slot: s.slot,
                    grams: s.grams.unwrap_or_default(),
                    profile: s.profile_name.clone(),
                    filament_type: s.filament_type.clone(),
                    color_hex: s.color_hex.clone(),
                })
                .collect(),
            ..Default::default()
        };
        return Ok(Some(
            printed(
                pool,
                me,
                slice,
                Some((printer_id, job)),
                &spools,
                finished,
                (skipped, end),
                &ran_out(&sliced),
            )
            .await?,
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
    let seconds = crate::repo::connections::job_seconds(pool, printer_id).await?;
    let at = now();
    let mut tx = pool.begin().await?;
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at, printer_id, outcome,
                            duration_s, started_at, finished_at, objects_skipped, skipped_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $5, $10, $11)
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
        .bind(seconds.map(|s| at - chrono::Duration::seconds(s)))
        // No grams to take off; how many objects were skipped is still said.
        .bind(i32::try_from(skipped.len()).unwrap_or(i32::MAX))
        .bind(skipped.iter().min().map(|p| i32::from(*p))),
    )
    .await?;
    for (i, t) in trays.iter().enumerate() {
        tx.run(
            q(r#"
            INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex, spool_id,
                                     printer_slot, printer_slot_label, estimated_grams,
                                     ran_out_at, ran_out_again_at, ran_out_spool_id)
            VALUES ($1, $2, NULL, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#)
            .bind(id)
            .bind(i as i16 + 1)
            .bind(&t.filament_type)
            .bind(&t.color_hex)
            .bind(match &t.ran_out {
                Some(r) => r.finished_spool_id,
                None => t.spool_id,
            })
            .bind(t.printer_slot)
            .bind(&t.label)
            // The count went from one spool to another, so it says nothing.
            .bind(
                t.estimated_grams
                    .filter(|g| *g > Decimal::ZERO && t.ran_out.is_none()),
            )
            .bind(t.ran_out.as_ref().map(|r| r.percent))
            .bind(t.ran_out.as_ref().and_then(|r| r.again))
            .bind(t.ran_out.as_ref().and_then(|r| r.spool_id)),
        )
        .await?;
    }
    tx.commit().await?;
    price_power(pool, id).await?;
    crate::repo::library::link_print(pool, me, id, name).await?;
    let print = get(pool, me, id).await?;
    crate::repo::activity::print(pool, me, None, &print, "from the printer; needs its grams").await;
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
               WHERE print_id = $1 AND printer_slot IS NOT NULL AND grams IS NULL \
                 AND ran_out_at IS NULL")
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

#[cfg(test)]
mod tests {
    use super::job_name;
    use uuid::Uuid;

    #[test]
    fn job_names_from_fingerprints() {
        let p = Uuid::nil();
        let f = |k: &str| format!("printer:{p}:{k}");
        assert_eq!(job_name(&f("task:77:Gift Box"), p), Some("Gift Box"));
        assert_eq!(job_name(&f("task:77:Gift Box#3"), p), Some("Gift Box"));
        assert_eq!(job_name(&f("task:77:a:b"), p), Some("a:b"));
        assert_eq!(job_name(&f("Cube@1764521600"), p), Some("Cube"));
        assert_eq!(job_name(&f("Cube@1764521600#2"), p), Some("Cube"));
        assert_eq!(job_name(&f("Plate #1@"), p), Some("Plate #1"));
        assert_eq!(job_name(&f("Cube"), p), None);
        assert_eq!(job_name("printer:other:task:1:Cube", p), None);
        assert_eq!(job_name("slice:abc", p), None);
    }
}
