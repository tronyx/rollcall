//! Telling, from what a Bambu Lab printer reports while it prints, that a
//! spool ran out partway and another finished the print.
//!
//! Every pause is noted, and every time the printer moved on to another
//! tray: the percent, the tray it fed from, and the spool in each slot then.
//! When the print ends, [`Watch::offer`] says which of those were a spool
//! running out. Most aren't, and change nothing. What it finds is only
//! offered on the Prints page: nothing comes off a spool by it.

use crate::repo::prints::RanOut;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

/// The end of the error codes that say the filament ran out, like
/// `0700_8011` for the first AMS. The front says which part of the printer.
const RAN_OUT: i64 = 0x8011;
/// The most notes kept for one print. One of many colors moves from tray to
/// tray hundreds of times, which says nothing about a spool, so of those
/// only the first few are kept.
const MAX_PAUSES: usize = 60;
const MAX_MOVES: usize = 4;

/// The spool in each of a printer's slots.
pub type Spools = BTreeMap<i16, Uuid>;

/// A pause, or a move to another tray without one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    /// The percent the printer showed. None until it says.
    percent: Option<u8>,
    /// The tray it fed from until then, and the one it went on with.
    tray: Option<i16>,
    next: Option<i16>,
    /// A pause, and not a move to another tray while printing.
    paused: bool,
    /// Still paused.
    open: bool,
    /// The printer said the filament ran out.
    error: bool,
    /// It was already paused when Rollcall got to the printer, so the spools
    /// may have been changed before they were noted.
    late: bool,
    /// The spool in each slot then. None until [`Watch::note_spools`].
    spools: Option<Spools>,
}

impl Stop {
    fn spool(&self, tray: i16) -> Option<Uuid> {
        self.spools.as_ref()?.get(&tray).copied()
    }
}

/// What is kept with the print's other details, so a restart of Rollcall
/// doesn't lose it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notes {
    /// When the printer says the print started, to tell it from the same
    /// job printed again.
    start: Option<String>,
    stops: Vec<Stop>,
}

/// What one report says, as far as it matters here.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub state: String,
    /// The printer's percent, once it gave one for this print.
    pub percent: Option<u8>,
    /// The tray it feeds from. None while it feeds from none.
    pub tray: Option<i16>,
    /// The print error, when this report has one (0 for none).
    pub error: Option<i64>,
    pub start: Option<String>,
}

/// Which filament of a print an offer is asked for.
pub enum Filament<'a> {
    /// The print's only one: whatever tray it came from.
    Only,
    /// The one fed from a tray, and the trays of all the print's filaments.
    From(i16, &'a [i16]),
}

/// The notes of the print being followed.
#[derive(Debug, Default, Clone)]
pub struct Watch {
    notes: Notes,
    /// The tray last seen feeding while it printed.
    fed: Option<i16>,
    /// Reports were missed since: a tray that changed meanwhile did so at a
    /// percent nobody saw.
    gap: bool,
    /// The printer says the filament ran out, for the pause it is in or the
    /// next one.
    error: bool,
    last: Option<Seen>,
}

impl Watch {
    /// A new print, or one found already running: nothing of the last one
    /// counts, and what came before this report wasn't seen.
    pub fn start(&mut self) {
        *self = Self {
            gap: true,
            ..Self::default()
        };
    }

    /// The connection was lost and is back.
    pub fn reconnected(&mut self) {
        self.gap = true;
    }

    /// Goes on with what was kept, after a restart of Rollcall.
    pub fn restore(&mut self, kept: Notes, start: Option<&str>) {
        if kept.stops.is_empty() || differ(kept.start.as_deref(), start) {
            return;
        }
        let last = self.last.take();
        *self = Self {
            notes: kept,
            gap: true,
            ..Self::default()
        };
        if let Some(seen) = last {
            self.seen(seen);
        }
    }

    pub fn notes(&self) -> &Notes {
        &self.notes
    }

    /// Whether a stop was just noted and waits for its spools.
    pub fn wants_spools(&self) -> bool {
        self.notes.stops.iter().any(|s| s.spools.is_none())
    }

    /// The spools in the slots now, for the stops just noted.
    pub fn note_spools(&mut self, spools: &Spools) {
        for s in &mut self.notes.stops {
            s.spools.get_or_insert_with(|| spools.clone());
        }
    }

    /// Takes in one report of a print that runs.
    pub fn seen(&mut self, seen: Seen) {
        self.last = Some(seen.clone());
        let Seen {
            state,
            percent,
            tray,
            error,
            start,
        } = seen;
        if let Some(e) = error {
            self.error = e > 0 && e & 0xFFFF == RAN_OUT;
        }
        // The same job printed again while Rollcall wasn't looking: a print
        // has one start, and its percent never goes back.
        let back = match (self.notes.stops.last().and_then(|s| s.percent), percent) {
            (Some(was), Some(is)) => is < was,
            _ => false,
        };
        if back || differ(self.notes.start.as_deref(), start.as_deref()) {
            self.notes = Notes::default();
            self.fed = None;
        }
        if start.is_some() {
            self.notes.start = start;
        }
        match state.as_str() {
            "PAUSE" => self.paused(percent, tray),
            "RUNNING" => self.running(percent, tray),
            _ => {}
        }
    }

    fn paused(&mut self, percent: Option<u8>, tray: Option<i16>) {
        let gap = self.gap;
        // Not the pause noted before the gap, when the print went on since.
        if let Some(s) = self.notes.stops.last_mut()
            && s.open
            && gap
            && percent.is_some()
            && s.percent != percent
        {
            s.open = false;
        }
        if !self.notes.stops.last().is_some_and(|s| s.open) {
            if self.notes.stops.iter().filter(|s| s.paused).count() >= MAX_PAUSES {
                return;
            }
            self.notes.stops.push(Stop {
                percent,
                // A tray the printer unloads as it pauses is no longer its
                // `tray_now`; after a gap, what it says now is better.
                tray: if gap {
                    tray.or(self.fed)
                } else {
                    self.fed.or(tray)
                },
                paused: true,
                open: true,
                late: gap,
                ..Stop::default()
            });
        }
        if let Some(s) = self.notes.stops.last_mut() {
            s.error |= self.error;
            s.percent = percent.or(s.percent);
        }
    }

    fn running(&mut self, percent: Option<u8>, tray: Option<i16>) {
        if let Some(s) = self.notes.stops.last_mut()
            && s.open
        {
            s.open = false;
            // It went on, so the error was dealt with.
            self.error = false;
        }
        if std::mem::take(&mut self.gap) {
            self.fed = None;
        }
        // Before the first percent the printer heats, calibrates, and
        // changes from the last print's filament to this one's.
        let (Some(tray), Some(percent)) = (tray, percent.filter(|p| *p > 0)) else {
            return;
        };
        let moved = self.fed.filter(|f| *f != tray);
        match (self.notes.stops.last_mut(), moved) {
            // The first tray fed from after the pause.
            (Some(s), _) if s.paused && s.next.is_none() => s.next = Some(tray),
            // It went on with the old tray for a moment.
            (Some(s), Some(from))
                if s.paused && s.percent == Some(percent) && s.tray == Some(from) =>
            {
                s.next = Some(tray);
            }
            (_, Some(from)) => {
                let moves = self.notes.stops.iter().filter(|s| !s.paused).count();
                if moves < MAX_MOVES {
                    self.notes.stops.push(Stop {
                        percent: Some(percent),
                        tray: Some(from),
                        next: Some(tray),
                        ..Stop::default()
                    });
                }
            }
            _ => {}
        }
        self.fed = Some(tray);
    }

    /// Every spool noted, to see which are still there.
    pub fn spools(&self) -> BTreeSet<Uuid> {
        self.notes
            .stops
            .iter()
            .filter_map(|s| s.spools.as_ref())
            .flat_map(|s| s.values().copied())
            .collect()
    }

    /// Whether, and where, a filament's spool ran out in the print that just
    /// finished. `now` is the spool in each slot at the end, and `known` the
    /// spools that are still there and yours to change.
    ///
    /// A pause counts when the printer said the filament ran out, or when
    /// the spool in the slot it fed from was changed during the pause or
    /// after it. A move to another tray without a pause counts only for a
    /// print of one filament: in others it's a change of color. Of several,
    /// the first is offered, and the percent of the next is said with it.
    pub fn offer(
        &self,
        filament: &Filament,
        now: &Spools,
        known: &HashSet<Uuid>,
    ) -> Option<RanOut> {
        struct Found {
            percent: u8,
            old: Option<Uuid>,
            new: Option<Uuid>,
        }
        let stops = &self.notes.stops;
        let mut found: Vec<Found> = Vec::new();
        for (i, s) in stops.iter().enumerate() {
            let Some(percent) = s.percent.filter(|p| (1..=99).contains(p)) else {
                continue;
            };
            // The spool in a slot after this stop: at the next one, else at
            // the end. A spool changed later belongs to a later stop.
            let after = |tray: i16| match stops[i + 1..].iter().find(|n| n.spools.is_some()) {
                Some(n) => n.spool(tray),
                None => now.get(&tray).copied(),
            };
            let changed = |tray: i16| {
                s.spool(tray)
                    // Merged into another entry, it's no other spool.
                    .filter(|old| known.contains(old))
                    .is_some_and(|old| after(tray) != Some(old))
            };
            let (from, to) = match filament {
                Filament::Only => {
                    let moved = s.tray.is_some() && s.next.is_some() && s.next != s.tray;
                    if !s.error && !moved && !s.tray.is_some_and(changed) {
                        continue;
                    }
                    (s.tray, s.next.or(s.tray))
                }
                Filament::From(tray, all) => {
                    if !s.paused {
                        continue;
                    }
                    // A tray found empty as the print changed to it: the
                    // spool that was changed says which it was.
                    let mut others = all.iter().filter(|t| changed(**t));
                    let at = match (s.tray.is_some_and(changed), others.next(), others.next()) {
                        (false, Some(one), None) if s.error => Some(*one),
                        _ => s.tray,
                    };
                    if at != Some(*tray) || !(s.error || changed(*tray)) {
                        continue;
                    }
                    (at, at)
                }
            };
            let old = from
                .filter(|t| !s.late || changed(*t))
                .and_then(|t| s.spool(t))
                .filter(|o| known.contains(o));
            // The same spool still in the slot, after the printer said it
            // ran out: nobody said which one went in.
            let new = to
                .filter(|t| !s.late || changed(*t) || s.next != s.tray)
                .and_then(after)
                .filter(|n| known.contains(n) && Some(*n) != old);
            match found.last_mut() {
                // Paused twice at one percent: one spool ran out.
                Some(last) if last.percent == percent => last.new = new.or(last.new),
                // The spool put in at the last one, said only now.
                Some(last) if !s.error && last.new.is_none() && last.old == old => last.new = new,
                _ => found.push(Found { percent, old, new }),
            }
        }
        let mut found = found.into_iter();
        let first = found.next()?;
        Some(RanOut {
            percent: first.percent.into(),
            again: found.next().map(|f| f.percent.into()),
            spool_id: first.old,
            finished_spool_id: first.new.filter(|n| Some(*n) != first.old),
        })
    }
}

fn differ(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Uuid = Uuid::from_u128(0xA);
    const B: Uuid = Uuid::from_u128(0xB);
    const C: Uuid = Uuid::from_u128(0xC);
    /// `0700_8011`, and a code that isn't about the filament running out.
    const RUNOUT: i64 = 0x0700_8011;
    const OTHER: i64 = 0x0300_8003;

    fn known() -> HashSet<Uuid> {
        [A, B, C].into()
    }

    fn slots(of: &[(i16, Uuid)]) -> Spools {
        of.iter().copied().collect()
    }

    /// A print that Rollcall saw start, with the spools in the slots.
    struct Sim {
        watch: Watch,
        slots: Spools,
    }

    impl Sim {
        fn new(of: &[(i16, Uuid)]) -> Self {
            let mut watch = Watch::default();
            watch.start();
            let mut sim = Self {
                watch,
                slots: slots(of),
            };
            sim.report("PREPARE", Some(0), None, None);
            sim
        }

        fn report(&mut self, state: &str, pct: Option<u8>, tray: Option<i16>, error: Option<i64>) {
            self.watch.seen(Seen {
                state: state.into(),
                percent: pct,
                tray,
                error,
                start: Some("1764500000".into()),
            });
            if self.watch.wants_spools() {
                self.watch.note_spools(&self.slots.clone());
            }
        }

        fn run(&mut self, pct: u8, tray: i16) -> &mut Self {
            self.report("RUNNING", Some(pct), Some(tray), None);
            self
        }

        fn pause(&mut self, pct: u8, error: Option<i64>) -> &mut Self {
            self.report("PAUSE", Some(pct), None, error);
            self
        }

        fn put(&mut self, tray: i16, spool: Uuid) -> &mut Self {
            self.slots.insert(tray, spool);
            self
        }

        fn only(&self) -> Option<RanOut> {
            self.watch.offer(&Filament::Only, &self.slots, &known())
        }

        fn from(&self, tray: i16, all: &[i16]) -> Option<RanOut> {
            self.watch
                .offer(&Filament::From(tray, all), &self.slots, &known())
        }
    }

    fn offer(
        percent: i16,
        again: Option<i16>,
        old: Option<Uuid>,
        new: Option<Uuid>,
    ) -> Option<RanOut> {
        Some(RanOut {
            percent,
            again,
            spool_id: old,
            finished_spool_id: new,
        })
    }

    #[test]
    fn a_pause_with_the_ran_out_error_is_offered() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(82, Some(RUNOUT));
        p.run(82, 0).run(99, 0);
        // Nobody said which spool went in.
        assert_eq!(p.only(), offer(82, None, Some(A), None));
        p.put(0, B);
        assert_eq!(p.only(), offer(82, None, Some(A), Some(B)));

        // The code in a report of its own, before the pause or during it.
        for before in [true, false] {
            let mut p = Sim::new(&[(0, A)]);
            p.run(40, 0);
            if before {
                p.report("RUNNING", Some(82), Some(0), Some(RUNOUT));
                p.pause(82, None);
            } else {
                p.pause(82, None).pause(82, Some(RUNOUT));
            }
            p.pause(82, Some(0)).run(83, 0);
            assert_eq!(p.only(), offer(82, None, Some(A), None), "{before}");
        }
    }

    #[test]
    fn a_spool_changed_during_a_pause_or_after_it_is_offered() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(60, None).put(0, B).run(61, 0);
        assert_eq!(p.only(), offer(60, None, Some(A), Some(B)));

        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(60, Some(OTHER)).run(61, 0).put(0, B);
        assert_eq!(p.only(), offer(60, None, Some(A), Some(B)));
        // Taken out of the slot, with no other picked.
        p.slots.clear();
        assert_eq!(p.only(), offer(60, None, Some(A), None));
    }

    #[test]
    fn other_pauses_change_nothing() {
        // The same spool goes on.
        let mut p = Sim::new(&[(0, A), (1, B)]);
        p.run(40, 0).pause(60, None).run(61, 0);
        assert_eq!(p.only(), None);
        // Another slot's spool was changed.
        p.put(1, C);
        assert_eq!(p.only(), None);
        // Some other error.
        p.pause(70, Some(OTHER)).run(71, 0);
        assert_eq!(p.only(), None);

        // The wrong spool put right without a pause.
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).put(0, B).run(41, 0);
        assert_eq!(p.only(), None);
        // And before a later pause.
        p.pause(50, None).run(51, 0);
        assert_eq!(p.only(), None);

        // The first spool picked for the slot, after a pause.
        let mut p = Sim::new(&[]);
        p.run(40, 0).pause(60, None).put(0, B).run(61, 0);
        assert_eq!(p.only(), None);

        // The spool was merged into another entry, or deleted.
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(60, None).put(0, B).run(61, 0);
        let left = [B].into();
        assert_eq!(p.watch.offer(&Filament::Only, &p.slots, &left), None);
    }

    /// An error that was dealt with isn't the next pause's.
    #[test]
    fn an_error_counts_for_its_own_pause_only() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(10, 0).pause(20, Some(RUNOUT)).run(20, 0);
        p.pause(50, None).run(51, 0);
        assert_eq!(p.only(), offer(20, None, Some(A), None));
    }

    #[test]
    fn a_percent_of_0_or_100_or_none_is_not_offered() {
        for pct in [Some(0), Some(100), None] {
            let mut p = Sim::new(&[(0, A)]);
            p.report("RUNNING", pct, Some(0), None);
            p.report("PAUSE", pct, None, Some(RUNOUT));
            p.put(0, B);
            p.report("RUNNING", pct, Some(0), None);
            assert_eq!(p.only(), None, "{pct:?}");
        }
        // It came a moment after the pause.
        let mut p = Sim::new(&[(0, A)]);
        p.report("RUNNING", None, Some(0), None);
        p.report("PAUSE", None, Some(0), Some(RUNOUT));
        p.report("PAUSE", Some(12), None, None);
        assert_eq!(p.only(), offer(12, None, Some(A), None));
    }

    #[test]
    fn of_several_the_first_is_offered_and_the_next_is_said() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(10, 0).pause(30, Some(RUNOUT)).put(0, B).run(31, 0);
        p.pause(60, Some(RUNOUT)).put(0, C).run(61, 0);
        assert_eq!(p.only(), offer(30, Some(60), Some(A), Some(B)));

        // Paused twice at one percent, with the spool changed in both.
        let mut p = Sim::new(&[(0, A)]);
        p.run(10, 0).pause(30, Some(RUNOUT)).put(0, B).run(30, 0);
        p.pause(30, None).put(0, C).run(31, 0);
        assert_eq!(p.only(), offer(30, None, Some(A), Some(C)));

        // The spool put in at 30% was only said after a later pause.
        let mut p = Sim::new(&[(0, A)]);
        p.run(10, 0).pause(30, Some(RUNOUT)).run(31, 0);
        p.pause(50, None).run(51, 0).put(0, B);
        assert_eq!(p.only(), offer(30, None, Some(A), Some(B)));
    }

    #[test]
    fn the_ams_moving_on_counts_for_one_filament_only() {
        let mut p = Sim::new(&[(0, A), (1, B)]);
        // The last print's tray, as this one heats up, isn't its first.
        p.run(0, 3).run(1, 0).run(40, 0);
        p.report("RUNNING", Some(55), None, None);
        p.run(55, 1).run(90, 1);
        assert_eq!(p.only(), offer(55, None, Some(A), Some(B)));
        assert_eq!(p.from(0, &[0, 1]), None);
        assert_eq!(p.from(1, &[0, 1]), None);

        // With the pause it may come with, it's one spool running out.
        for first in [0, 1] {
            let mut p = Sim::new(&[(0, A), (1, B)]);
            p.run(40, 0).pause(55, Some(RUNOUT));
            p.run(55, first).run(55, 1).run(90, 1);
            assert_eq!(p.only(), offer(55, None, Some(A), Some(B)), "{first}");
        }

        // It moved on while reports were missed: nobody saw at what percent.
        let mut p = Sim::new(&[(0, A), (1, B)]);
        p.run(40, 0).watch.reconnected();
        p.run(70, 1);
        assert_eq!(p.only(), None);
    }

    #[test]
    fn of_several_filaments_the_one_that_fed_is_offered() {
        let all = [0, 1];
        let mut p = Sim::new(&[(0, A), (1, B)]);
        p.run(10, 0).run(20, 1).run(30, 0);
        // A pause for a change of color.
        p.pause(35, None).run(35, 1);
        assert_eq!(p.from(0, &all), None);
        assert_eq!(p.from(1, &all), None);
        p.pause(50, Some(RUNOUT)).put(1, C).run(51, 1);
        assert_eq!(p.from(0, &all), None);
        assert_eq!(p.from(1, &all), offer(50, None, Some(B), Some(C)));

        // The tray it changed to was empty: the spool changed says which.
        let mut p = Sim::new(&[(0, A), (1, B)]);
        p.run(10, 0).pause(50, Some(RUNOUT)).put(1, C).run(51, 1);
        assert_eq!(p.from(0, &all), None);
        assert_eq!(p.from(1, &all), offer(50, None, Some(B), Some(C)));
    }

    #[test]
    fn notes_outlast_a_restart() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(82, Some(RUNOUT));
        let json = serde_json::to_string(p.watch.notes()).unwrap();
        // Still paused when Rollcall is back, with the spool changed.
        let back = |state: &str, pct: u8, start: &str| {
            let mut q = Sim::new(&[(0, B)]);
            q.watch.start();
            q.watch.seen(Seen {
                state: state.into(),
                percent: Some(pct),
                tray: Some(0),
                error: None,
                start: Some(start.into()),
            });
            q.watch
                .restore(serde_json::from_str(&json).unwrap(), Some(start));
            q.watch.note_spools(&slots(&[(0, B)]));
            q.run(pct + 1, 0);
            q
        };
        for state in ["PAUSE", "RUNNING"] {
            let q = back(state, 82, "1764500000");
            assert_eq!(q.only(), offer(82, None, Some(A), Some(B)), "{state}");
            assert_eq!(q.watch.notes().stops.len(), 1, "{state}");
        }
        // Another pause, later in the print.
        let q = back("PAUSE", 90, "1764500000");
        assert_eq!(q.watch.notes().stops.len(), 2);
        // The same job from the start: the percent went back, or the
        // printer says it started at another time.
        assert_eq!(back("RUNNING", 5, "1764500000").only(), None);
        assert_eq!(back("RUNNING", 90, "1764599999").only(), None);
        // Ended while Rollcall was away.
        let mut q = Watch::default();
        q.restore(serde_json::from_str(&json).unwrap(), Some("1764500000"));
        assert_eq!(
            q.offer(&Filament::Only, &slots(&[(0, B)]), &known()),
            offer(82, None, Some(A), Some(B))
        );
    }

    /// Paused before the connection was back: the spool noted may be the
    /// new one already, so it isn't named unless it was changed since.
    #[test]
    fn a_pause_not_seen_to_begin_names_no_spool_by_itself() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).watch.reconnected();
        p.pause(82, Some(RUNOUT)).run(83, 0);
        assert_eq!(p.only(), offer(82, None, None, None));
        p.put(0, B);
        assert_eq!(p.only(), offer(82, None, Some(A), Some(B)));
    }

    #[test]
    fn a_new_print_starts_without_notes() {
        let mut p = Sim::new(&[(0, A)]);
        p.run(40, 0).pause(82, Some(RUNOUT));
        p.watch.start();
        p.run(1, 0).pause(90, None).run(91, 0);
        assert_eq!(p.only(), None);
    }

    #[test]
    fn a_print_of_many_colors_keeps_few_notes() {
        let mut p = Sim::new(&[(0, A), (1, B)]);
        for i in 0..2000i16 {
            p.run(50, i % 2);
        }
        assert_eq!(p.watch.notes().stops.len(), MAX_MOVES);
        for _ in 0..200 {
            p.pause(60, None).run(60, 0);
        }
        assert_eq!(p.watch.notes().stops.len(), MAX_MOVES + MAX_PAUSES);
    }
}
