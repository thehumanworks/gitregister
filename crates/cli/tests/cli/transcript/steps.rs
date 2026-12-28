//! The promises of the models of sharing and of purge that `transcript --fetch` has to keep, over generated steps: two clones, a
//! remote that both use, and one that only the second clone uses. Commands of either clone run while the second one is on its way.

use std::path::PathBuf;

use super::world::*;
use crate::disturbed::Disturbed;
use crate::processes::gits;
use crate::random::Rng;
use crate::sync::{Two, refs, session_name};
use crate::{Fixture, git, run_on};

/// What only the second clone captures.
const OWN: &str = "codex:2";

struct World {
    two: Two,
    beta: String,
    minutes: u64,
    told: Vec<String>,
}

impl World {
    fn new(git_program: PathBuf) -> World {
        let two = shared(git_program);
        let beta = second(&two.b, "beta");
        two.b.ok(&["share", "beta", "all"]);
        let ran = two.run(&two.b, &["share", "origin", "all"]);
        assert_eq!(ran.status, 0);
        two.b.did(OWN, "of my own", 1, "HEAD");
        World {
            two,
            beta,
            minutes: 1,
            told: Vec::new(),
        }
    }

    /// The first clone works on and shares it.
    fn goes_on(&mut self) {
        self.minutes += 1;
        goes_on(&self.two.a, self.minutes);
        self.told.push(format!("a syncs state {}", self.minutes));
    }

    /// Runs a command of the second clone, while the first one works on at one of its requests for the lock.
    fn runs(&mut self, arguments: &[&str], crossed_at: usize) -> crate::Ran {
        self.told
            .push(format!("b {arguments:?}, crossed at {crossed_at}"));
        let mut machine = self.two.machine(&self.two.b);
        if crossed_at > 0 {
            self.minutes += 1;
            let (code, minutes) = (self.two.a.code.clone(), self.minutes);
            let mut requests = 0;
            machine.before_lock = Some(Box::new(move || {
                requests += 1;
                if requests == crossed_at {
                    works_on(&code, minutes);
                }
            }));
        }
        run_on(arguments, &mut machine)
    }

    /// The first clone works on and shares it, and the second one asks after the tree came to the remote and before its entry did.
    /// That comes at the first request for the lock after the look. Says how often the remote was looked at.
    fn runs_between_tree_and_entry(&mut self) -> (crate::Ran, usize) {
        const LEDGER: &str = "refs/register/ledger";
        let ledger = |remote: &str| git(remote, &["rev-parse", LEDGER]).trim().to_string();
        // It knows of a state that it lacks, or it would ask nobody, and has all of that ledger, so the look at it takes no lock.
        self.goes_on();
        let before = ledger(&self.two.remote);
        let ran = self.runs(&["fetch"], 0);
        self.keeps("a fetch ends", ran.status == 0, &ran.err);
        self.goes_on();
        let (remote, after) = (self.two.remote.clone(), ledger(&self.two.remote));
        git(&remote, &["update-ref", LEDGER, &before]);
        self.told
            .push("b asks before the entry is there".to_string());
        let mut machine = at_request(&self.two, &self.two.b, 2, move || {
            git(&remote, &["update-ref", LEDGER, &after]);
        });
        let ran = run_on(&FETCH, &mut machine);
        // The other remote may be asked before.
        let is_look = |one: &&String| one.contains("ls-remote -- origin ");
        let looks = machine.git.iter().filter(is_look);
        let looks = looks.count();
        drop(machine);
        (ran, looks)
    }

    #[track_caller]
    fn keeps(&self, promise: &str, holds: bool, more: &str) {
        assert!(holds, "{promise}: {:#?} {more}", self.told);
    }

    /// Nothing that the first clone captured is on the remote of the second one, whatever it has fetched to read.
    fn only_own_transcripts_are_sent(&self) {
        let there = refs(&self.beta, "refs/register/sessions/").into_iter();
        let mut others = there.filter(|(name, _)| *name != session_name(OWN));
        self.keeps(
            "Sharing.OnlyOwnTranscriptsAreSent",
            others.next().is_none(),
            "",
        );
        // And none of it is among what the second clone calls its own.
        let own = refs_of(&self.two.b, SESSION);
        let is_kept = own.iter().all(|name| *name != session_name(SESSION));
        self.keeps("Sharing.OnlyOwnTranscriptsAreSent", is_kept, "");
    }
}

fn goes_on(a: &Fixture, minutes: u64) {
    works_on(&a.code, minutes);
}

/// The first clone captures more of the session and sends it.
fn works_on(code: &str, minutes: u64) {
    let dir = std::path::Path::new(code).parent().unwrap();
    let start = crate::recorded::transcript(SESSION, &format!("{MARKER} is what I ask for"), 1);
    let cwd = format!("\"cwd\":\"{code}\",\"model\"");
    let more: String = (1..minutes)
        .map(|minute| {
            let at = 1_790_600_060 + 60 * minute;
            format!("{{\"kind\":\"response\",\"at\":{at},\"text\":\"More.\"}}\n")
        })
        .collect();
    let file = dir.join(format!("more-{minutes}.jsonl"));
    std::fs::write(&file, start.replacen("\"model\"", &cwd, 1) + &more).unwrap();
    for arguments in [&["import", file.to_str().unwrap()][..], &["sync", "origin"]] {
        let ran = run_on(arguments, &mut Disturbed::new(code));
        assert_eq!(ran.status, 0, "{arguments:?}: {}", ran.err);
    }
}

// REQ-SYNC-007, REQ-SYNC-006, REQ-PRIV-001: whatever the two clones do in between, an honest transcript is never refused, and what was
// fetched to be read is never sent on. A tree can be on the remote before its entry: the first look at it is not the last.
// model: Sharing.NoHonestTranscriptIsRefused, Sharing.OnlyOwnTranscriptsAreSent
#[test]
fn an_honest_transcript_is_neither_refused_nor_sent_on() {
    let (mut printed, mut torn) = (0, 0);
    for seed in 0..4u64 {
        let mut rng = Rng::new(seed);
        let mut world = World::new(gits()[seed as usize % gits().len()].clone());
        for _ in 0..6 {
            match rng.below(7) {
                0 => world.goes_on(),
                1 => {
                    let ran = world.runs(&["sync"], 0);
                    world.keeps("a sync ends", ran.status == 0, &ran.err);
                }
                2 => {
                    let ran = world.runs(&["fetch"], 0);
                    world.keeps("a fetch ends", ran.status == 0, &ran.err);
                }
                kind => {
                    let ran = if kind == 3 {
                        let (ran, looks) = world.runs_between_tree_and_entry();
                        world.keeps("it looks again", looks == 2, &ran.err);
                        torn += 1;
                        ran
                    } else {
                        world.runs(&FETCH, rng.below(4))
                    };
                    let is_honest = !ran.err.contains("refused") && ran.status == 0;
                    world.keeps("Sharing.NoHonestTranscriptIsRefused", is_honest, &ran.err);
                    world.keeps("it is printed", ran.out.contains(MARKER), "");
                    printed += 1;
                }
            }
            world.only_own_transcripts_are_sent();
        }
        let ran = world.runs(&["sync", "beta"], 0);
        world.keeps("a sync ends", ran.status == 0, &ran.err);
        world.only_own_transcripts_are_sent();
        let there = refs(&world.beta, "refs/register/sessions/");
        assert_eq!(there.len(), 1, "its own transcript is there");
    }
    assert!(printed > 8 && torn > 1, "{printed} {torn}");
}
