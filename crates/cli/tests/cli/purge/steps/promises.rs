//! The promises of the model, looked at when nobody runs.

use super::super::*;
use super::world::{Kept, NAMES, OTHER, REMOTES, There, World};

impl World {
    /// The promises about how things are.
    #[track_caller]
    pub(super) fn keeps(&self, clones: &[Kept; 2], there: &[There; 2]) {
        let all = (clones, there, &self.senders);
        for (at, one) in clones.iter().enumerate() {
            let is_gone = !one.says_finished() || !one.has_content;
            self.holds("Purge.FinishedHereIsGoneHere", is_gone, all);
            let is_said = !(one.is_purged && self.held[at]) || !one.says_finished();
            self.holds("Purge.WhatIsHeldIsSaid", is_said, all);
            for name in one.untold.iter().filter(|_| one.is_purged) {
                // A purge that left no file is found by its refs.
                let is_found = !one.has_file && one.has_refs;
                let is_said = one.names(name) || is_found || self.given_up.contains(name);
                self.holds("Purge.KnownThereIsSaid", is_said, all);
            }
            let name = crate::sync::session_name(OTHER);
            let has_ref = self.fixture(at).refs().contains(&name);
            self.holds("Purge.OtherSessionStays", has_ref, all);
            // Git fails when anything of it is missing.
            git(self.fixture(at).store(), &["rev-list", "--objects", &name]);
            self.holds(
                "Purge.OtherSessionStays",
                self.fixture(at).holds("stays"),
                all,
            );
        }
        for (remote, name) in NAMES.iter().enumerate() {
            let place = self.place(remote);
            git(
                place,
                &["rev-list", "--objects", &crate::sync::session_name(OTHER)],
            );
            let (senders, is_exempt) = &self.senders[remote];
            let is_out = self.given_up.contains(*name) || *is_exempt;
            if there[remote].session.is_empty() || is_out {
                continue;
            }
            let is_finished = clones.iter().all(Kept::says_finished);
            self.holds("Purge.FinishedEverywhereIsNowhere", !is_finished, all);
            let knows = |at: usize| clones[at].is_purged && REMOTES[at].contains(name);
            if knows(0) || knows(1) {
                // A purge that left no file is found by its refs, and the remotes with it.
                let is_named = |at: usize| {
                    clones[at].names(name)
                        || (clones[at].is_purged && !clones[at].has_file && clones[at].has_refs)
                };
                let has_not_learned =
                    there[remote].has_tombstone && senders.iter().any(|at| !clones[*at].is_purged);
                let is_said = is_named(0) || is_named(1) || has_not_learned;
                self.holds("Purge.WhatStaysThereIsSaid", is_said, all);
            }
        }
    }

    /// The promises about what a step may do.
    #[track_caller]
    pub(super) fn keeps_since(
        &self,
        (before, there): (&[Kept; 2], &[There; 2]),
        (after, now): (&[Kept; 2], &[There; 2]),
        runs: &[(usize, &str)],
    ) {
        let all = (before, after, now);
        for at in [0, 1] {
            let was_rid = before[at].is_purged && !before[at].has_content;
            let is_rid = !after[at].has_content && !after[at].has_refs;
            self.holds("Purge.PurgedStaysAway", !was_rid || is_rid, all);
            let was_purged = !before[at].is_purged || after[at].is_purged;
            self.holds("Purge.PurgedStaysAway", was_purged, all);
            for (name, is_ordered) in &before[at].remotes {
                let remote = NAMES.iter().position(|one| one == name).unwrap();
                let entry = after[at].remotes.iter().find(|(one, _)| one == name);
                let is_kept = match entry {
                    Some((_, is_ordered_now)) => *is_ordered_now || !is_ordered,
                    None => {
                        let is_gone =
                            now[remote].session.is_empty() || !self.senders[remote].0.is_empty();
                        self.given_up.contains(name) || (is_gone && now[remote].has_tombstone)
                    }
                };
                self.holds("Purge.OwedIsRemembered", is_kept, all);
            }
        }
        for (remote, name) in NAMES.iter().enumerate() {
            if there[remote] == now[remote] {
                continue;
            }
            let may = |(at, command): &(usize, &str)| {
                let has_consent = match *name {
                    "alpha" => *at == 1 && self.has_consent[1],
                    _ => self.has_consent[0] || *at == 1,
                };
                REMOTES[*at].contains(name)
                    && *command != "fetch"
                    && (has_consent || self.is_ordered[*at])
            };
            self.holds("Purge.NothingUnasked", runs.iter().any(may), all);
        }
    }
}
