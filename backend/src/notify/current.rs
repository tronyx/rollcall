//! What is true now for an account: every event that holds, read from the
//! inventory, the prints, the printers and the readings.

use super::{Event, HUMIDITY_SLACK, Item, Notifier, Now, RECENT, item};
use crate::{
    error::AppResult,
    models::{LinkState, PrintFilter, PrintOutcome, SpoolFilter, SpoolStatus, SpoolView},
    repo::{
        connections, drying, equipment, humidity, maintenance, notifications, orders, prints,
        reorder, spools, wear,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn spool_name(s: &SpoolView) -> String {
    let product = s.product_name.as_deref().unwrap_or(&s.material_code);
    let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
    if let Some(code) = &s.label_code {
        name.push_str(&format!(" ({code})"));
    }
    name
}

fn grams(g: rust_decimal::Decimal) -> String {
    format!("{} g left", g.round_dp(0))
}

impl Notifier {
    /// For a print waiting for a spool: what to take off the shelf and
    /// which printer to put it in, since filament only comes off a spool
    /// that's in a printer slot. "Check out Bambu PLA Basic · Ivory White
    /// from the shelf into P3C".
    async fn check_out_hint(&self, p: &crate::models::Print) -> AppResult<Option<String>> {
        let mut wanted: Vec<String> = Vec::new();
        for s in p
            .slots
            .iter()
            .filter(|s| s.status == crate::models::PrintSlotStatus::Pending && s.spool_id.is_none())
        {
            let name = match s.profile_filament_id {
                Some(id) => self
                    .pool
                    .opt::<(String, String, String)>(
                        crate::db::q(
                            "SELECT b.name, coalesce(f.product_name, m.code), f.color_name \
                             FROM filaments f JOIN brands b ON b.id = f.brand_id \
                             JOIN materials m ON m.id = f.material_id WHERE f.id = $1",
                        )
                        .bind(id),
                    )
                    .await?
                    .map(|(b, product, color)| format!("{b} {product} · {color}")),
                None => None,
            };
            let name = name
                .or_else(|| s.profile_name.clone())
                .or_else(|| s.filament_type.clone());
            if let Some(n) = name
                && !wanted.contains(&n)
            {
                wanted.push(n);
            }
        }
        if wanted.is_empty() {
            return Ok(None);
        }
        let into = match &p.printer_name {
            Some(n) => format!("into {n}"),
            None => "into the printer".to_string(),
        };
        Ok(Some(format!(
            "Check out {} from the shelf {into}",
            wanted.join(" and ")
        )))
    }

    /// What's true now for an account. `since` is how far back things that
    /// happened at a moment still count; `told` is what was told already.
    pub(super) async fn current(
        &self,
        owner: Uuid,
        since: DateTime<Utc>,
        told: &HashSet<String>,
    ) -> AppResult<Now> {
        let mut now = Now::default();
        let mine: Vec<SpoolView> = spools::list_spools(&self.pool, owner, &SpoolFilter::default())
            .await?
            .into_iter()
            .filter(|s| s.owner_id == owner)
            .collect();
        for s in &mine {
            if s.is_low_stock {
                now.put(
                    format!("low:{}", s.id),
                    Event::LowStock,
                    item(
                        "spool",
                        s.id,
                        spool_name(s),
                        Some(grams(s.remaining_weight_g)),
                    ),
                );
            }
            if s.needs_drying
                && let Some(by) = s.dry_by
            {
                now.put(
                    format!("dry:{}:{}", s.id, by.format("%Y-%m-%d")),
                    Event::DryingDue,
                    item("spool", s.id, spool_name(s), None),
                );
            }
        }
        // Used-up spools aren't among the ones listed above.
        for s in notifications::emptied_spools(&self.pool, owner, since).await? {
            let product = s.product_name.as_deref().unwrap_or(&s.material_code);
            let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
            if let Some(code) = &s.label_code {
                name.push_str(&format!(" ({code})"));
            }
            now.put(
                format!("empty:{}", s.id),
                Event::SpoolEmptied,
                item("spool", s.id, name, None),
            );
        }
        self.humidity(owner, &mine, told, &mut now).await?;
        // A drying session whose time ran out: the spool is out of the
        // Drying status by then, so it's told as something that happened.
        for d in drying::timed_out(&self.pool, owner, since).await? {
            let detail = d.plan().map(|plan| format!("{plan} are up"));
            now.put(
                format!("dried:{}", d.id),
                Event::DryingFinished,
                item("spool", d.spool_id, d.spool_name, detail),
            );
        }
        // A filament that was told stays told until it's restocked, so a
        // pace that wavers around the days ahead is one message.
        let reordered: HashSet<Uuid> = told
            .iter()
            .filter_map(|k| k.strip_prefix("reorder:")?.parse().ok())
            .collect();
        for r in reorder::to_tell(&self.pool, owner, &reordered).await? {
            now.put(
                format!("reorder:{}", r.filament_id),
                Event::Reorder,
                item("filament", r.filament_id, r.name, Some(r.reason)),
            );
        }
        // Past its "replace after" limit, until its counters are reset.
        for w in wear::due(&self.pool, owner).await? {
            now.put(
                format!("wear:{}", w.equipment_id),
                Event::MaintenanceDue,
                item("equipment", w.equipment_id, w.name, w.due_reason),
            );
        }
        // A printer's maintenance task at its interval, until it's done:
        // done and due again is news again.
        for t in maintenance::due(&self.pool, owner).await? {
            let since = t.last_done_at.unwrap_or(t.created_at);
            now.put(
                format!("maint:{}:{}", t.id, since.timestamp()),
                Event::MaintenanceDue,
                item(
                    "maintenance_task",
                    t.id,
                    format!("{}: {}", t.printer_name, t.name),
                    t.due_reason,
                ),
            );
        }
        // Fewer than it keeps: told once, and again only after it has been
        // back at its Keep at least.
        for e in equipment::running_low(&self.pool, owner).await? {
            let detail = e
                .keep_at_least
                .map(|k| format!("{} left, keep {k}", e.quantity));
            now.put(
                format!("equip_low:{}", e.id),
                Event::EquipmentLow,
                item("equipment", e.id, e.name, detail),
            );
        }
        let waiting = prints::list(
            &self.pool,
            owner,
            &PrintFilter {
                pending: true,
                limit: Some(100),
                ..PrintFilter::default()
            },
        )
        .await?;
        for p in waiting {
            // Its file couldn't be read, so it waits for its grams; else for
            // a spool.
            let grams = p
                .slots
                .iter()
                .any(|s| s.status == crate::models::PrintSlotStatus::Pending && s.grams.is_none());
            let event = if grams {
                Event::PrintNeedsGrams
            } else {
                Event::PrintPending
            };
            let detail = if grams {
                None
            } else {
                self.check_out_hint(&p).await?
            };
            now.put(
                format!("print:{}", p.id),
                event,
                item("print", p.id, p.name, detail),
            );
        }
        for p in notifications::recent_prints(&self.pool, owner, since).await? {
            let detail = match (&p.printer_name, p.grams.filter(|g| *g > Decimal::ZERO)) {
                (Some(n), Some(g)) => Some(format!("on {n}, {} g", g.round_dp(0))),
                (Some(n), None) => Some(format!("on {n}")),
                (None, Some(g)) => Some(format!("{} g", g.round_dp(0))),
                (None, None) => None,
            };
            let (key, event) = match p.outcome {
                PrintOutcome::Success => (format!("done:{}", p.id), Event::PrintFinished),
                PrintOutcome::Failed => (format!("fail:{}", p.id), Event::PrintFailed),
            };
            now.put(key, event, item("print", p.id, p.name, detail));
        }
        // The shop this account works in, its own or a shared one.
        let shop = orders::shop_of(&self.pool, owner).await?.owner_id;
        for o in orders::news(&self.pool, shop, since, crate::db::now()).await? {
            use orders::OrderNewsKind as K;
            let (key, event) = match o.what {
                K::CameIn => ("onew", Event::EtsyOrder),
                K::Accepted => ("oyes", Event::QuoteAccepted),
                K::Due => ("odue", Event::OrderDue),
                K::Late => ("olate", Event::OrderDue),
                K::PaymentLate => ("opay", Event::PaymentLate),
                K::Paid => ("opaid", Event::OrderPaid),
                K::Status => ("ostatus", Event::OrderStatus),
            };
            now.put(
                format!("{key}:{}:{}", o.order, o.mark),
                event,
                item("order", o.order, o.name, Some(o.detail)),
            );
        }
        self.printers(owner, told, &mut now).await?;
        if notifications::is_admin(&self.pool, owner).await? {
            let b = notifications::backup_state(&self.pool).await?;
            // Since the first failure after one that worked: failing
            // every minute is one thing to tell, until one works again.
            if let Some(t) = b.last_backup_error_at {
                now.put(
                    format!("backup_failed:{}", t.timestamp()),
                    Event::BackupFailed,
                    Item {
                        kind: "backup",
                        id: None,
                        name: "Automatic backup".into(),
                        detail: b.last_backup_error.clone(),
                    },
                );
            }
            // A backup that was written but then failed its check or
            // wasn't copied to the remote storage is told as failed above,
            // not as made.
            let made = b
                .last_backup_at
                .filter(|_| b.last_backup_error_at.is_none());
            if let Some(t) = made.filter(|t| *t >= since) {
                now.put(
                    format!("backup_ok:{}", t.timestamp()),
                    Event::BackupOk,
                    Item {
                        kind: "backup",
                        id: None,
                        name: "Backup".into(),
                        detail: Some(t.format("%Y-%m-%d %H:%M UTC").to_string()),
                    },
                );
            }
            if let Some(n) = crate::update::status().newer {
                now.put(
                    format!("update:{}", n.commit),
                    Event::UpdateAvailable,
                    Item {
                        kind: "update",
                        id: None,
                        name: format!("Build {}", n.commit),
                        detail: Some(if n.changes == 1 {
                            "1 change".to_string()
                        } else {
                            format!("{} changes", n.changes)
                        }),
                    },
                );
            }
        }
        Ok(now)
    }

    /// Spools whose newest humidity reading of the last day is over the
    /// account's limit.
    async fn humidity(
        &self,
        owner: Uuid,
        mine: &[SpoolView],
        told: &HashSet<String>,
        now: &mut Now,
    ) -> AppResult<()> {
        let Some(limit) = notifications::humidity_alert(&self.pool, owner).await? else {
            return Ok(());
        };
        let latest =
            notifications::latest_humidity(&self.pool, owner, crate::db::now() - RECENT).await?;
        for s in mine {
            if matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived) {
                continue;
            }
            let Some(pct) = latest.get(&s.id) else {
                continue;
            };
            let key = format!("humid:{}", s.id);
            if *pct > limit || (told.contains(&key) && *pct > limit - HUMIDITY_SLACK) {
                let pct = pct.normalize();
                // A loaded spool is at its printer, as everywhere else.
                let place = if s.in_printers.is_empty() {
                    s.location_name.clone()
                } else {
                    Some(
                        s.in_printers
                            .iter()
                            .map(|p| format!("{} slot {}", p.printer_name, p.slot + 1))
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                };
                let detail = match place {
                    Some(place) => format!("{pct}% in {place}"),
                    None => format!("{pct}%"),
                };
                now.put(
                    key,
                    Event::HumidityHigh,
                    item("spool", s.id, spool_name(s), Some(detail)),
                );
            }
        }
        // A reading for a location goes for the spools kept there, and in
        // the locations inside it that have no newer reading of their own:
        // one thing to tell for the place, not one for each spool.
        let places =
            humidity::latest_by_location(&self.pool, owner, crate::db::now() - RECENT).await?;
        if places.is_empty() {
            return Ok(());
        }
        let parents = humidity::parents(&self.pool, owner).await?;
        let mut held: HashMap<Uuid, u32> = HashMap::new();
        for s in mine {
            if matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived) {
                continue;
            }
            let measured = s.location_id.and_then(|at| {
                humidity::chain(&parents, at)
                    .into_iter()
                    .find(|place| places.contains_key(place))
            });
            // Rolls in one of its owner's printer slots aren't kept there.
            let kept = s
                .spools_left
                .max(1)
                .saturating_sub(s.in_printers.len() as u32);
            if let (Some(place), true) = (measured, kept > 0) {
                *held.entry(place).or_default() += kept;
            }
        }
        for (place, (name, pct)) in places {
            // An empty box may be as humid as it likes.
            let Some(n) = held.get(&place) else {
                continue;
            };
            let key = format!("humid:loc:{place}");
            if pct > limit || (told.contains(&key) && pct > limit - HUMIDITY_SLACK) {
                let detail = format!(
                    "{}%, with {n} spool{}",
                    pct.normalize(),
                    if *n == 1 { "" } else { "s" }
                );
                now.put(
                    key,
                    Event::HumidityHigh,
                    item("location", place, name, Some(detail)),
                );
            }
        }
        Ok(())
    }

    /// Printers out of reach for `OFFLINE_GRACE`, back after that was told,
    /// or reporting an error.
    async fn printers(&self, owner: Uuid, told: &HashSet<String>, now: &mut Now) -> AppResult<()> {
        let Some(printers) = self.printers.get() else {
            return Ok(());
        };
        let mut rows = connections::list(&self.pool, owner).await?;
        // A hosted Rollcall follows no printer itself, only through a
        // connector: one it left offline for having none isn't away, and its
        // owner couldn't do anything about being told. What was told of it
        // before (a restore) is cleared, as nothing here keeps it. A
        // printer that goes through a connector is followed, and told of.
        if crate::net::hosted() {
            rows.retain(|r| r.connector_id.is_some());
        }
        if rows.is_empty() {
            return Ok(());
        }
        let names = notifications::printer_names(&self.pool, owner).await?;
        for r in rows.into_iter().filter(|r| r.enabled) {
            let live = printers.live(r.printer_id).await;
            let name = names
                .get(&r.printer_id)
                .cloned()
                .unwrap_or_else(|| "Printer".into());
            let key = format!("offline:{}", r.printer_id);
            match self.away_for(r.printer_id, live.state) {
                // Once told it stays told until the printer is back, also
                // across a restart, when the count starts again.
                Some(away) if away >= self.grace() || told.contains(&key) => now.put(
                    key,
                    Event::PrinterOffline,
                    item("printer", r.printer_id, name.as_str(), live.message.clone()),
                ),
                Some(away) => now.look_at(
                    crate::db::now()
                        + chrono::Duration::from_std(self.grace().saturating_sub(away))
                            .unwrap_or_default()
                        + chrono::Duration::seconds(1),
                ),
                None if live.state == LinkState::Online && told.contains(&key) => now
                    .back
                    .push((key, item("printer", r.printer_id, name.as_str(), None))),
                None => {}
            }
            if live.state == LinkState::Online
                && let Some(state) = error_state(&live)
            {
                let what = if state == "ATTENTION" {
                    "It needs you at the printer"
                } else {
                    "It reports an error"
                };
                let detail = match live.job.as_deref().filter(|j| !j.is_empty()) {
                    Some(job) => format!("{what}, on {job}"),
                    None => what.to_string(),
                };
                now.put(
                    format!("perr:{}:{state}", r.printer_id),
                    Event::PrinterError,
                    item("printer", r.printer_id, name.as_str(), Some(detail)),
                );
            }
            // What the printer itself says is wrong (a Bambu Lab printer's
            // HMS messages and print errors), each told once, by its code.
            if live.state == LinkState::Online {
                for fault in &live.faults {
                    let detail = match live.job.as_deref().filter(|j| !j.is_empty()) {
                        Some(job) => format!("{} (on {job})", fault.text),
                        None => fault.text.clone(),
                    };
                    now.put(
                        format!("perr:{}:{}", r.printer_id, fault.code),
                        Event::PrinterError,
                        item("printer", r.printer_id, name.as_str(), Some(detail)),
                    );
                }
            }
        }
        Ok(())
    }
}

/// The printer's own state when it's one that needs someone: Klipper's
/// `error`, PrusaLink's `ERROR` and `ATTENTION`, and OctoPrint's `Error`,
/// `Error: <what the printer said>` (older versions) and `Offline after
/// error`, which is what it says once it has dropped a printer that
/// reported one. OctoPrint's are all the one error, told once.
pub(super) fn error_state(live: &crate::models::Live) -> Option<&'static str> {
    let state = live.print_state.as_deref()?.trim().to_ascii_uppercase();
    if state == "ATTENTION" {
        Some("ATTENTION")
    } else if state.starts_with("ERROR") || state.starts_with("OFFLINE AFTER ERROR") {
        Some("ERROR")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each kind of printer's way of saying it needs someone.
    #[test]
    fn printers_say_they_need_someone() {
        let state = |s: &str| {
            error_state(&crate::models::Live {
                print_state: Some(s.to_string()),
                ..Default::default()
            })
        };
        // Klipper, PrusaLink.
        assert_eq!(state("error"), Some("ERROR"));
        assert_eq!(state("ERROR"), Some("ERROR"));
        assert_eq!(state("ATTENTION"), Some("ATTENTION"));
        // OctoPrint: now, in older versions, and after it dropped the printer.
        assert_eq!(state("Error"), Some("ERROR"));
        assert_eq!(state("Error: Too many consecutive timeouts"), Some("ERROR"));
        assert_eq!(state("Offline after error"), Some("ERROR"));
        for fine in ["Operational", "Printing", "Offline", "Paused", "FINISH", ""] {
            assert_eq!(state(fine), None, "{fine}");
        }
        assert_eq!(error_state(&crate::models::Live::default()), None);
    }
}
