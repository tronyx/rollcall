//! What logging a print shares between the kinds of printer: telling the
//! open pages, trying a step again, and writing a print for a printer whose
//! slots are its tools.

use crate::{
    db::Db,
    events::{self, Change, Events},
    gcode::SlicedPrint,
    repo::{connections, prints},
};
use rust_decimal::Decimal;
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

/// Tells the owner's open pages that prints and spools changed.
pub(super) async fn announce(pool: &Db, events: &Events, owner: Uuid) {
    let users = events::audience(pool, owner)
        .await
        .unwrap_or_else(|_| vec![owner]);
    for topic in ["prints", "spools"] {
        events.send(Change {
            topic: topic.into(),
            client: None,
            users: users.clone(),
        });
    }
}

/// Tells the owner's open pages that a slot's spool changed.
pub(super) async fn announce_slots(pool: &Db, events: &Events, owner: Uuid) {
    let users = events::audience(pool, owner)
        .await
        .unwrap_or_else(|_| vec![owner]);
    for topic in ["printers", "spools"] {
        events.send(Change {
            topic: topic.into(),
            client: None,
            users: users.clone(),
        });
    }
}

/// How often logging a print that ended is tried before it's given up on.
pub(super) const LOG_TRIES: u32 = 3;
/// How long a Bambu Lab printer's print waits between those tries; the
/// polled printers wait one poll.
pub(super) const LOG_WAIT: Duration = Duration::from_secs(5);

/// Runs a step of logging a print that can fail for a moment (the database
/// busy, a download cut off), up to `LOG_TRIES` times. Every step is safe to
/// run again: a print is logged once for its printer and job, whatever
/// number of times it's asked for.
pub(super) async fn retried<T, F>(
    printer_id: Uuid,
    wait: Duration,
    mut step: impl FnMut() -> F,
) -> Result<T, String>
where
    F: Future<Output = Result<T, String>>,
{
    let mut tries = 1;
    loop {
        match step().await {
            Ok(v) => return Ok(v),
            Err(e) if tries >= LOG_TRIES => return Err(e),
            Err(e) => {
                tracing::info!("printer {printer_id}: {e}; trying again");
                tries += 1;
                tokio::time::sleep(wait).await;
            }
        }
    }
}

/// Remembers that a printer's job is dealt with, after it was logged or
/// couldn't be: it's not looked at again. When this fails after the print
/// was logged, the job comes round again and `prints` finds it's there.
pub(super) async fn job_done(pool: &Db, printer_id: Uuid, key: &str) {
    if let Err(e) = connections::set_job(pool, printer_id, key, true).await {
        tracing::warn!("printer {printer_id}: {e}");
    }
}

/// The share of a print's filament used when it stopped at `percent`.
pub fn part_of(print: &SlicedPrint, percent: u8) -> SlicedPrint {
    let mut out = print.clone();
    if percent >= 100 {
        return out;
    }
    let share = Decimal::from(percent) / Decimal::from(100);
    for s in &mut out.slots {
        s.grams = (s.grams * share).round_dp(2);
    }
    out.slots.retain(|s| s.grams > Decimal::ZERO);
    out
}

/// Logs a print from a printer whose slots are its tools: slicer filament
/// N comes off the spool on tool T(N-1).
#[allow(clippy::too_many_arguments)]
pub(super) async fn log_on_tools(
    pool: &Db,
    printer_id: Uuid,
    owner: Uuid,
    key: &str,
    name: &str,
    sliced: &SlicedPrint,
    finished: bool,
    percent: u8,
) -> Result<bool, String> {
    let used = part_of(sliced, if finished { 100 } else { percent });
    if used.slots.is_empty() {
        return Ok(false);
    }
    let slots = connections::slots(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    let spools: HashMap<i16, Uuid> = used
        .slots
        .iter()
        .filter_map(|s| {
            let spool = slots.iter().find(|p| p.slot == s.slot - 1)?.spool_id;
            Some((s.slot, spool))
        })
        .collect();
    let name = if name.is_empty() {
        "Untitled print"
    } else {
        name
    };
    let title = if finished {
        name.to_string()
    } else {
        format!("{name} (stopped at {percent}%)")
    };
    prints::create_from_printer(
        pool, owner, printer_id, key, &title, &used, &spools, finished,
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::SlotUsage;

    #[test]
    fn a_stopped_print_uses_its_share() {
        let p = SlicedPrint {
            slots: vec![
                SlotUsage {
                    slot: 1,
                    grams: Decimal::new(2000, 2),
                    profile: None,
                    filament_type: None,
                    color_hex: None,
                },
                SlotUsage {
                    slot: 2,
                    grams: Decimal::new(1, 2),
                    profile: None,
                    filament_type: None,
                    color_hex: None,
                },
            ],
            ..Default::default()
        };
        let half = part_of(&p, 40);
        assert_eq!(half.slots.len(), 1);
        assert_eq!(half.slots[0].grams, Decimal::new(800, 2));
        assert_eq!(part_of(&p, 100).slots.len(), 2);
    }
}
