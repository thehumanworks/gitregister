//! The two clones and the two remotes, what is done to them, and what they look like after it.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use register_core::sync::purge::unburied;
use register_host::{Limits, Store};

use super::super::others::by_hand;
use super::super::traces::second_remote;
use super::super::*;
use crate::disturbed::Fault;
use crate::real;

/// The other session, which nobody purges.
pub(super) const OTHER: &str = "codex:7";
pub(super) const KEPT: &str = "refs/kept/x";
pub(super) const TRANSCRIPT: &str = "zorblax once more";

/// The clones by their number: the second one alone knows the remote `alpha`.
pub(super) const REMOTES: [&[&str]; 2] = [&["origin"], &["alpha", "origin"]];

/// When another command runs to its end: before a request for the lock, or before a push, which needs no lock.
#[derive(Debug, Clone, Copy)]
pub(super) enum When {
    Request(usize),
    Push(usize),
}

/// What disturbs a command.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Trouble {
    /// A write that is the last one, or that fails.
    pub(super) at_write: Option<(usize, Fault)>,
    /// Another command, the clone where it runs, and when.
    pub(super) crossing: Option<(usize, &'static str, When)>,
    /// Whether the store cannot be packed.
    pub(super) is_unpacked: bool,
}

/// What a clone or a remote looks like when nobody runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Kept {
    pub(super) is_purged: bool,
    pub(super) has_file: bool,
    pub(super) is_open: bool,
    /// The remotes of the file, and whether each was ordered.
    pub(super) remotes: Vec<(String, bool)>,
    pub(super) has_refs: bool,
    /// The remotes whose ledger, as the store has it, has records of the session and no tombstone.
    pub(super) untold: Vec<String>,
    /// Whether any object or state file has something of the session.
    pub(super) has_content: bool,
}

impl Kept {
    pub(super) fn of(one: &Fixture) -> Kept {
        let id = key(SESSION).id().as_str().to_string();
        let ledger = one.ledger();
        let state = ledger.session(&key(SESSION));
        let file = fs::read(one.note(SESSION)).ok();
        let file = file.map(|bytes| match Purging::parse(&bytes) {
            Ok(Parsed::Known(purging)) => purging,
            other => panic!("{other:?}"),
        });
        let has_state = |state: &str| one.names(&format!("state/{state}")).contains(&id);
        Kept {
            is_purged: state.is_some_and(|state| state.purged()),
            has_file: file.is_some(),
            is_open: file.as_ref().is_some_and(Purging::is_open_here),
            remotes: file.map_or(vec![], |file| {
                let remotes = file.remotes().iter();
                let remotes = remotes.map(|one| (one.remote.as_str().to_string(), one.is_ordered));
                remotes.collect()
            }),
            has_refs: !one.led_to().is_empty(),
            untold: untold(one),
            has_content: one.holds(MARKER)
                || ["captured", "facts", "sessions"]
                    .iter()
                    .any(|state| has_state(state)),
        }
    }

    /// Whether the clone says that the purge is finished.
    pub(super) fn says_finished(&self) -> bool {
        self.is_purged && !self.has_file && !self.has_refs
    }

    pub(super) fn names(&self, remote: &str) -> bool {
        self.remotes.iter().any(|(name, _)| name == remote)
    }
}

/// The remotes whose ledger, as the store has it, has records of the session and does not say that it is purged.
fn untold(one: &Fixture) -> Vec<String> {
    let (mut host, layout) = (real(&one.code), one.layout());
    let mut store = Store::new(&mut host, &layout, Limits::default());
    let kept = store.remotes().unwrap();
    let ledgers = kept.into_iter().filter_map(|(name, kept)| {
        let ledger = store.read_ledger(&kept.ledger?).unwrap();
        (!unburied(&BTreeSet::from([&key(SESSION)]), &ledger).is_empty()).then_some(name)
    });
    ledgers.collect()
}

/// What a remote has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct There {
    pub(super) session: String,
    pub(super) has_tombstone: bool,
    pub(super) ledger: String,
}

pub(super) struct World {
    pub(super) two: Two,
    pub(super) second: String,
    /// The clones, the remotes, and a copy of each as it was at the start.
    pub(super) saved: Vec<(String, String)>,
    pub(super) has_consent: [bool; 2],
    /// Whether a person ran `purge` in the clone since the start, and it came to a file.
    pub(super) is_ordered: [bool; 2],
    pub(super) given_up: BTreeSet<String>,
    /// The clones that can have sent what each remote has of the session, and whether the exception of ARCHITECTURE 5.6 is there:
    /// the sender was killed after its push while a purge of its clone ran.
    pub(super) senders: [(BTreeSet<usize>, bool); 2],
    pub(super) held: [bool; 2],
    pub(super) minutes: u64,
    /// What everything looked like after the last step.
    pub(super) last: Option<([Kept; 2], [There; 2])>,
    /// What was done, for the message of a promise that does not hold.
    pub(super) told: Vec<String>,
}

pub(super) const NAMES: [&str; 2] = ["origin", "alpha"];

impl World {
    pub(super) fn new(git_program: std::path::PathBuf) -> World {
        let two = Two::with_session("all", git_program);
        // The second clone has worked on the other session too, so each of the four places has it.
        two.b.did(OTHER, "stays there", 1, "HEAD");
        for one in [&two.b, &two.a] {
            two.sync(one, &[], 0);
        }
        let second = second_remote(&two, &two.b, true);
        let places = [&two.a.code, &two.b.code, &two.remote, &second];
        let saved = places.into_iter().enumerate();
        let saved = saved.map(|(at, place)| (place.clone(), two.a.dir.at(&format!("saved-{at}"))));
        let saved: Vec<(String, String)> = saved.collect();
        for (from, to) in &saved {
            crate::copy(from, to);
        }
        World {
            two,
            second,
            saved,
            has_consent: [true; 2],
            is_ordered: [false; 2],
            given_up: BTreeSet::new(),
            senders: [(BTreeSet::from([0]), false), (BTreeSet::from([1]), false)],
            held: [false; 2],
            minutes: 3,
            last: None,
            told: Vec::new(),
        }
    }

    /// Puts everything back to the start.
    pub(super) fn begins(&mut self) {
        for (from, to) in &self.saved {
            crate::copy(to, from);
        }
        self.has_consent = [true; 2];
        self.is_ordered = [false; 2];
        self.given_up.clear();
        self.senders = [(BTreeSet::from([0]), false), (BTreeSet::from([1]), false)];
        self.held = [false; 2];
        self.last = None;
        self.told.clear();
    }

    /// The start, but nobody has sent a transcript of the session yet. The ledgers of the remotes know it.
    pub(super) fn begins_unsent(&mut self) {
        self.begins();
        for remote in [0, 1] {
            let name = crate::sync::session_name(SESSION);
            git(self.place(remote), &["update-ref", "-d", &name]);
        }
        self.senders = Default::default();
    }

    pub(super) fn fixture(&self, at: usize) -> &Fixture {
        [&self.two.a, &self.two.b][at]
    }

    pub(super) fn clones(&self) -> [Kept; 2] {
        [Kept::of(&self.two.a), Kept::of(&self.two.b)]
    }

    pub(super) fn place(&self, remote: usize) -> &str {
        [&self.two.remote, &self.second][remote]
    }

    pub(super) fn theres(&self) -> [There; 2] {
        [0, 1].map(|at| {
            let place = self.place(at);
            let refs = crate::sync::refs(place, "refs/register/");
            let value = |name: &str| {
                let found = refs.iter().find(|(one, _)| one == name);
                found.map_or(String::new(), |(_, id)| id.clone())
            };
            let ledger = value("refs/register/ledger");
            let paths = git(place, &["ls-tree", "-r", "--name-only", &ledger]);
            There {
                session: value(&crate::sync::session_name(SESSION)),
                has_tombstone: paths.contains("tombstones/"),
                ledger,
            }
        })
    }

    #[track_caller]
    pub(super) fn holds(&self, promise: &str, is_kept: bool, of: impl std::fmt::Debug) {
        assert!(is_kept, "{promise}: {of:#?}\nafter {:#?}", self.told);
    }

    /// Runs a command in a clone and looks at every promise.
    #[track_caller]
    pub(super) fn runs(&mut self, at: usize, arguments: &[&str], trouble: Trouble) -> Ran {
        self.told.push(format!("{at}: {arguments:?} {trouble:?}"));
        let (before, there) = self
            .last
            .take()
            .unwrap_or_else(|| (self.clones(), self.theres()));
        let mut machine = self.two.machine(self.fixture(at));
        machine.at_write = trouble.at_write;
        machine.refuses = trouble.is_unpacked.then_some(" gc ");
        let has_crossed = Rc::new(Cell::new(false));
        if let Some((other, command, when)) = trouble.crossing {
            let (code, crossed) = (self.fixture(other).code.clone(), has_crossed.clone());
            let (mut times, number) = match when {
                When::Request(number) | When::Push(number) => (0, number),
            };
            let cross = Box::new(move || {
                times += 1;
                if times == number {
                    crossed.set(true);
                    let words: Vec<&str> = command.split(' ').collect();
                    let ran = run_on(&words, &mut Disturbed::new(&code));
                    assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
                }
            });
            match when {
                When::Request(_) => machine.before_lock = Some(cross),
                When::Push(_) => machine.before_push = Some(cross),
            }
        }
        let ran = run_on(arguments, &mut machine);
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        let is_killed =
            matches!(trouble.at_write, Some((write, Fault::EndsAfter)) if write <= machine.writes);
        drop(machine);
        let crossing = trouble.crossing.filter(|_| has_crossed.get());
        if crossing.is_some() {
            self.told.push("   it was crossed".to_string());
        }
        let runs = [
            Some((at, arguments[0])),
            crossing.map(|(at, command, _)| (at, command.split(' ').next().unwrap())),
        ];
        let runs: Vec<(usize, &str)> = runs.into_iter().flatten().collect();
        let (after, now) = (self.clones(), self.theres());

        for (at, _) in runs.iter().filter(|(_, command)| *command == "purge") {
            self.is_ordered[*at] |= after[*at].has_file || after[*at].is_purged;
        }
        for (remote, _) in NAMES.iter().enumerate() {
            let has_come =
                !now[remote].session.is_empty() && now[remote].session != there[remote].session;
            if has_come {
                let senders = runs.iter().filter(|(_, command)| *command == "sync");
                let senders: BTreeSet<usize> = senders.map(|(at, _)| *at).collect();
                let is_exempt = is_killed
                    && crossing.is_some_and(|(other, command, _)| {
                        other == at && command.starts_with("purge")
                    });
                self.senders[remote] = (senders, is_exempt);
            }
            if now[remote].session.is_empty() {
                self.senders[remote] = (BTreeSet::new(), false);
            }
        }
        self.keeps(&after, &now);
        self.keeps_since((&before, &there), (&after, &now), &runs);
        let is_alone = crossing.is_none() && !is_killed && !trouble.is_unpacked;
        if ran.status == 0 && is_alone && trouble.at_write.is_none() {
            // Nobody is told that it is done when it is not.
            self.holds("said", !after[at].is_open, (&ran.out, &after));
            if arguments[0] == "purge" {
                self.holds("said", after[at].says_finished(), (&ran.out, &after));
            }
        }
        if arguments[0] == "purge"
            && is_alone
            && arguments.last() == Some(&"--json")
            && ran.out.contains("\"result\"")
        {
            for (remote, result) in results(&ran.json()) {
                let there = &now[NAMES.iter().position(|name| *name == remote).unwrap()];
                let is_done = result != "done" || (there.session.is_empty() && there.has_tombstone);
                self.holds("Purge.DoneThereIsGoneThere", is_done, (&ran.out, &now));
            }
        }
        self.last = Some((after, now));
        ran
    }

    pub(super) fn capture(&mut self, at: usize) {
        self.told.push(format!("{at}: captures"));
        self.last = None;
        let one = self.fixture(at);
        let was = Kept::of(one);
        one.put_at(
            one.worked_here(SESSION, TRANSCRIPT, self.minutes),
            1_790_000_000 + self.minutes,
        );
        assert_eq!(one.import().status, 0);
        self.minutes += 1;
        let is = self.clones()[at].clone();
        self.holds(
            "Purge.PurgedStaysAway",
            !was.is_purged || was.has_content || !is.has_content,
            is,
        );
        if !was.is_purged {
            self.fixture(at).ok(&["link", "HEAD", SESSION]);
        }
    }

    /// Somebody keeps a commit of the session, or lets it go.
    pub(super) fn turns_holder(&mut self, at: usize) {
        let one = self.fixture(at);
        let name = crate::sync::session_name(SESSION);
        match self.held[at] {
            true => {
                by_hand(one, &["update-ref", "-d", KEPT]);
            }
            false if one.refs().contains(&name) => {
                by_hand(one, &["update-ref", KEPT, &name]);
            }
            false => return,
        }
        self.held[at] = !self.held[at];
        self.told.push(format!("{at}: held {}", self.held[at]));
    }

    /// The first clone changes its mind about `origin`, or the second one about `alpha`.
    pub(super) fn turns_consent(&mut self, at: usize) {
        let level = if self.has_consent[at] { "none" } else { "all" };
        self.fixture(at).ok(&["share", NAMES[at], level]);
        self.has_consent[at] = !self.has_consent[at];
        self.told.push(format!("{at}: shares {level}"));
    }

    /// Nobody holds anything any more, everybody runs what they run every day, and a person purges when that is not enough.
    #[track_caller]
    pub(super) fn finishes(&mut self) {
        for at in [0, 1] {
            if self.held[at] {
                self.turns_holder(at);
            }
        }
        let nothing = Trouble::default();
        let has_begun = |one: &Kept| one.is_purged || one.has_file;
        if !self.clones().iter().any(has_begun) {
            self.runs(
                self.minutes as usize % 2,
                &["purge", SESSION, "--json"],
                nothing,
            );
        }
        for _ in 0..2 {
            for at in [0, 1] {
                self.runs(at, &["sync"], nothing);
            }
        }
        let is_plain = self.has_consent == [true; 2] && self.given_up.is_empty();
        if !is_plain {
            for at in [0, 1] {
                self.runs(at, &["purge", SESSION, "--json"], nothing);
            }
        }
        let (clones, there) = (self.clones(), self.theres());
        let is_rid = |one: &Kept| one.says_finished() && !one.has_content;
        self.holds(
            "Purge.APurgeIsFinished",
            clones.iter().all(is_rid),
            (&clones, &there),
        );
        for (remote, name) in NAMES.iter().enumerate() {
            let is_gone = there[remote].session.is_empty() || self.given_up.contains(*name);
            self.holds("Purge.ALatePushIsUndone", is_gone, (&clones, &there));
        }
    }
}
