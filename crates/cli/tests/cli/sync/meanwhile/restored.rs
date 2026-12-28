//! `--restore` beside other clones and other programs: it brings the newest that is known, joins what somebody else put back,
//! leaves nothing behind, and no transcript goes without its entry (the model `verification/models/sharing`).

use std::rc::Rc;

use register_cli::sync::command::{Asked, run};
use register_host::Limits;

use super::super::history::mirror;
use super::super::*;
use super::cut::{before_the_lock_when, is_cut, killed_when};
use crate::recorded::tombstone;

/// The value of the ledger of the remote.
fn ledger_there(two: &Two) -> Option<String> {
    let ledger = two.refs().into_iter().find(|(name, _)| name == LEDGER_REF);
    ledger.map(|(_, id)| id)
}

/// How many refs of sessions the remote has.
fn sessions_there(two: &Two) -> usize {
    let refs = two.refs().into_iter();
    refs.filter(|(name, _)| name != LEDGER_REF).count()
}

/// Notes in a file of the remote each session ref that arrives, and whether the ledger there has an entry of the session then.
fn watch(two: &Two) -> String {
    let seen = two.a.dir.at("arrived");
    let script = format!(
        "case \"$1\" in refs/register/sessions/*) has=no; git ls-tree -r --name-only {LEDGER_REF} 2>/dev/null | grep '^sessions/' | grep -q \"${{1##*/}}\" && has=yes; echo \"$has $1 $3\" >> '{seen}';; esac"
    );
    two.hook("update", &script);
    seen
}

fn lines(path: &str) -> Vec<String> {
    let seen = fs::read_to_string(path).unwrap_or_default();
    seen.lines().map(str::to_string).collect()
}

/// The value that each push of a run sent for the refs of sessions.
fn pushed_sessions(machine: &Disturbed) -> Vec<&String> {
    let pushes = machine.git.iter().filter(|line| line.contains(" push "));
    pushes
        .filter(|line| line.contains("refs/register/sessions/"))
        .collect()
}

// REQ-LEDGER-005: another program of the clone took something newer in just before the push of `--restore`, or was killed when
// only the copy of the ledger of the remote had it. What goes back is that.
// model: Sharing.ARestoreBringsTheNewest
#[test]
fn a_restore_asks_again_what_was_accepted_last() {
    for git_program in gits() {
        for is_killed in [false, true] {
            let two = Rc::new(Two::sharing("ledger", git_program.clone()));
            two.a.did("codex:1", "one", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.b.did("codex:2", "two", 1, "HEAD");
            two.sync(&two.b, &[], 0);
            let newer = ledger_there(&two);
            mirror(&two);
            // The last lock before the first push is the one for the question.
            let saved = [
                (two.a.register(), two.a.dir.at("saved")),
                (two.remote.clone(), two.a.dir.at("saved.git")),
            ];
            for (from, to) in &saved {
                crate::copy(from, to);
            }
            let mut machine = two.machine(&two.a);
            two.sync_on(&mut machine, &["--restore"], 0);
            let push = machine.git.iter().position(|line| line.contains(" push "));
            let locks = machine.git_before_lock.iter();
            let last = locks.filter(|before| **before <= push.unwrap()).count();
            drop(machine);
            assert_ne!(ledger_there(&two), newer);
            for (from, to) in &saved {
                crate::copy(to, from);
            }
            let others = Rc::clone(&two);
            let mut machine = two.machine(&two.a);
            // Later than the push of the other clone: the same records in a commit of this run are another commit.
            machine.now += 60_000_000_000;
            let count = std::cell::Cell::new(0);
            before_the_lock_when(
                &mut machine,
                move || {
                    count.set(count.get() + 1);
                    count.get() == last
                },
                move || {
                    others.sync(&others.b, &["--restore"], 0);
                    if is_killed {
                        let is_so = || is_cut(&others.a);
                        killed_when(&others, &others.a, &["fetch", "origin"], is_so);
                    } else {
                        others.sync(&others.a, &[], 0);
                    }
                    mirror(&others);
                },
            );
            two.sync_on(&mut machine, &["--restore"], 0);
            drop(machine);
            assert_eq!(ledger_there(&two), newer, "killed: {is_killed}");
            assert_eq!(two.a.ledger(), two.b.ledger());
            assert_eq!(two.a.error(), None);
        }
    }
}

// REQ-LEDGER-005, REQ-LEDGER-002: somebody who knew less was faster, and went on from there. The two histories are joined, and nobody
// has to give one up.
// model: Sharing.ClonesSettle
#[test]
fn a_restore_joins_what_somebody_else_put_back() {
    for git_program in gits() {
        for goes_on in [false, true] {
            let two = Two::sharing("ledger", git_program.clone());
            two.b.did("codex:1", "one", 1, "HEAD");
            two.sync(&two.b, &[], 0);
            two.sync(&two.a, &[], 0);
            two.a.did("codex:2", "two", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            let of_a = ledger_there(&two).unwrap();
            mirror(&two);
            two.sync(&two.b, &["--restore"], 0);
            if goes_on {
                two.b.did("codex:3", "three", 1, "HEAD");
                two.sync(&two.b, &[], 0);
            }
            let of_b = ledger_there(&two).unwrap();
            assert_ne!(of_a, of_b);

            let one = two.sync(&two.a, &[], 2);
            assert_eq!(ends(&one), as_ends("replaced", "not tried"));
            assert!(text(&one, "error").contains("'gitregister sync --restore origin'"));
            let dry = two.sync(&two.a, &["--restore", "--dry-run"], 0);
            assert_eq!(ledger_there(&two).unwrap(), of_b);
            let one = two.sync(&two.a, &["--restore"], 0);
            for name in ["records", "transcripts", "refs", "held"] {
                assert_eq!(dry.get(name), one.get(name), "{goes_on}: {name}");
            }
            // The records of codex:2.
            assert_eq!(sent(&one), [1, 1, 0, 0]);
            let parents = ["rev-list", "--parents", "-1", LEDGER_REF];
            let parents = git(&two.remote, &parents);
            let parents: Vec<&str> = parents.split_whitespace().skip(1).collect();
            assert_eq!(parents, [&of_b, &of_a], "{goes_on}");

            for of in [&two.b, &two.a] {
                let one = two.sync(of, &[], 0);
                assert_eq!((sent(&one), of.error()), ([0; 4], None));
                assert_eq!(two.run(of, &["verify"]).status, 0);
            }
            let records = two.records_on_remote().len();
            assert_eq!(records, 4 + 2 * usize::from(goes_on));
            assert_eq!(two.a.ledger().len(), records);
            assert_eq!(two.a.ledger(), two.b.ledger());
        }
    }
}

// REQ-LEDGER-005, ARCHITECTURE section 7.2: two histories that are together over a limit are not joined on the remote. No clone could
// read that ledger, and the one that is there now can be read.
#[test]
fn two_histories_are_not_joined_over_the_limits() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.b.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    two.sync(&two.a, &[], 0);
    two.a.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    mirror(&two);
    two.b.did("codex:3", "three", 1, "HEAD");
    two.sync(&two.b, &["--accept"], 0);
    let before = (two.refs(), two.a.ledger());
    let restore = |ledger_files: usize, is_dry: bool| {
        let asked = Asked {
            had_register: true,
            remote: Some("origin"),
            is_dry,
            accept: false,
            restore: true,
        };
        let limits = Limits {
            ledger_files,
            ..Limits::default()
        };
        run(&mut &mut two.machine(&two.a), &asked, limits, "gitregister")
    };
    // Each side has four records and the file `format`, and both together have six and that file.
    for is_dry in [true, false] {
        let said = restore(6, is_dry).notes.join(" ");
        let says = "together over the limit of 6 files";
        assert!(said.contains(says), "dry: {is_dry}: {said}");
        assert_eq!((two.refs(), two.a.ledger()), before);
    }
    assert_eq!(two.a.error(), Some("invalid"));
    assert_eq!(restore(7, false).notes, [""; 0]);
    assert_eq!((two.records_on_remote().len(), two.a.error()), (6, None));
}

// REQ-LEDGER-005, REQ-SYNC-005: the transcripts that a restore did not get to, or that whoever put the ledger back did not have, go
// with the next restore, although the remote has its ledger.
// model: Sharing.ARestoreLeavesNothingBehind
#[test]
fn a_second_restore_finishes_the_first() {
    for git_program in gits() {
        for is_killed in [true, false] {
            let two = Two::sharing("all", git_program.clone());
            two.a.did("codex:1", "one", 1, "HEAD");
            two.a.did("codex:2", "two", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.sync(&two.b, &[], 0);
            // Only what the store keeps of the remote has these transcripts, so that no plain run sends them.
            two.b.knows_the_transcripts(&two.remote);
            let before = two.refs();
            mirror(&two);
            if is_killed {
                killed_when(&two, &two.b, &["sync", "origin", "--restore"], || {
                    ledger_there(&two).is_some()
                });
            } else {
                two.a.ok(&["share", "origin", "ledger"]);
                two.sync(&two.a, &["--restore"], 0);
            }
            assert_eq!((two.refs().len(), sessions_there(&two)), (1, 0));
            let restore = |more: &[&str]| {
                let ran = [&["sync", "origin", "--json", "--restore"], more].concat();
                let ran = two.run(&two.b, &ran);
                assert_eq!(ran.status, 0, "{}", ran.err);
                assert!(!ran.err.contains("nothing to restore"), "{}", ran.err);
                about(&ran, "origin")
            };
            let (dry, one) = (restore(&["--dry-run"]), restore(&[]));
            assert_eq!(transcripts(&one), ["codex:1", "codex:2"], "{is_killed}");
            assert_eq!(dry.get("transcripts"), one.get("transcripts"));
            assert_eq!((two.refs(), two.b.error()), (before, None));
            // Then there is nothing left, and it says so.
            let ran = two.run(&two.b, &["sync", "origin", "--restore"]);
            assert_eq!(ran.status, 0);
            assert!(ran.err.contains("nothing to restore"), "{}", ran.err);
        }
    }
}

// REQ-LEDGER-005, REQ-SYNC-005: the ledger that goes back does not describe one of the transcripts that the store kept. It goes only
// when the plain run has sent its entry, which this clone knows from another remote.
// model: Sharing.ARestoredTranscriptHasItsEntry
#[test]
fn a_transcript_goes_back_after_its_entry() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        let alpha = two.a.dir.at("alpha.git");
        git("/", &["init", "-q", "--bare", &alpha]);
        for one in [&two.a, &two.b] {
            git(&one.code, &["remote", "add", "alpha", &alpha]);
        }
        git(&two.a.code, &["push", "-q", "alpha", "main"]);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two.sync(&two.b, &[], 0);
        two.a.did("codex:2", "two", 1, "HEAD");
        two.a.ok(&["share", "alpha", "all"]);
        assert_eq!(two.run(&two.a, &["sync", "alpha"]).status, 0);
        assert_eq!(two.run(&two.b, &["fetch", "alpha"]).status, 0);
        // Both transcripts, although the ledger that B accepted from `origin` has an entry for one.
        two.b.knows_the_transcripts(&alpha);
        let of_two = refs(&alpha, &session_name("codex:2"));
        mirror(&two);
        let seen = watch(&two);
        two.sync(&two.b, &["--restore"], 0);
        assert_eq!(refs(&two.remote, &session_name("codex:2")), of_two);
        assert_eq!(sessions_there(&two), 2);
        let seen = lines(&seen);
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen.iter().all(|line| line.starts_with("yes ")), "{seen:?}");
    }
}

// REQ-LEDGER-005, REQ-PRIV-001, REQ-SYNC-005: the ledger of the new start says that a state was replaced, scrubbed or purged. The clone
// that had sent it judges by that ledger as well, before its own has the entry.
// model: Sharing.ARestoredTranscriptHasItsEntry
#[test]
fn what_the_new_start_replaced_does_not_come_back() {
    for git_program in gits() {
        for what in ["replaced", "scrubbed", "purged"] {
            let two = Two::sharing("ledger", git_program.clone());
            two.a.ok(&["share", "origin", "all"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.sync(&two.b, &[], 0);
            let old = two.session_on_remote("codex:1").unwrap();
            let state = two.a.snapshots("codex:1");
            mirror(&two);
            let accepts = || {
                // Another time, so that it is another history and not the very commit that A had made.
                let mut machine = two.machine(&two.b);
                machine.now += 60_000_000_000;
                two.sync_on(&mut machine, &["--accept"], 0);
            };
            if what != "replaced" {
                // A remote that never had the session gets no tombstone of it.
                accepts();
            }
            match what {
                "replaced" => {
                    // The same session went on, and B has it, where the clone of A is elsewhere.
                    two.b
                        .put_at(two.a.worked_here("codex:1", "one", 3), 1_790_000_900);
                    assert_eq!(two.b.import().status, 0);
                    two.b.ok(&["link", "HEAD", "codex:1"]);
                    two.b.ok(&["allow", "codex:1"]);
                    two.a.ok(&["allow", "codex:1"]);
                    assert_ne!(two.b.snapshots("codex:1"), state);
                }
                "scrubbed" => two.b.add(vec![tombstone("codex:1", Some(&state[0]))]),
                _ => assert_eq!(two.run(&two.b, &["purge", "codex:1"]).status, 0),
            }
            accepts();
            assert_eq!(two.refs().len(), 1);
            let of_b = ledger_there(&two).unwrap();
            let mut machine = two.machine(&two.a);
            two.sync_on(&mut machine, &["--restore"], 0);
            let wrong = pushed_sessions(&machine).into_iter();
            let wrong: Vec<&String> = wrong.filter(|line| line.contains(&old)).collect();
            assert_eq!(wrong, [""; 0], "{what}");
            drop(machine);
            assert_eq!(two.session_on_remote("codex:1"), None, "{what}");
            let parents = ["rev-list", "--parents", LEDGER_REF];
            assert!(git(&two.remote, &parents).contains(&format!(" {of_b}")));
            two.sync(&two.b, &[], 0);
            assert_eq!(two.a.ledger(), two.b.ledger(), "{what}");
        }
    }
}
