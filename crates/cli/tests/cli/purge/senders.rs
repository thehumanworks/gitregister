//! What a `sync` does after its push when a purge ran in the same clone meanwhile (ARCHITECTURE section 5.6, "the sender asks
//! afterwards"; DECISIONS D75).

use std::cell::Cell;
use std::rc::Rc;
use std::thread::JoinHandle;

use super::traces::{about_to_send, crossed_at, has_session, sync_crossed_by, waits_for};
use super::*;
use crate::disturbed::{Fault, Lost};
use crate::real;

const LEDGER: &str = "refs/register/ledger";
const KEPT_LEDGER: &str = "refs/register/remotes/origin/ledger";

/// The moment at which a purge has looked at the remote for the last time and asks for the lock to note how it ended there.
#[derive(Clone)]
struct End {
    place: String,
    note: String,
    /// Which request for the lock it is, of those that find the file here and the tombstone there.
    number: usize,
}

impl End {
    /// Finds out when that is, in a purge that nobody disturbs. Everything is as before then.
    fn of(two: &Two, one: &Fixture) -> End {
        let saved = [
            (one.register(), one.dir.at("saved")),
            (two.remote.clone(), one.dir.at("saved.git")),
        ];
        for (from, to) in &saved {
            crate::copy(from, to);
        }
        let mut end = End {
            place: two.remote.clone(),
            note: one.note(SESSION),
            number: 0,
        };
        let count = Rc::new(Cell::new(0));
        let (seen, at) = (count.clone(), end.clone());
        let mut machine = two.machine(one);
        machine.before_lock = Some(Box::new(move || {
            seen.set(seen.get() + usize::from(at.is_late()));
        }));
        purge_on(&mut machine, SESSION, 0);
        drop(machine);
        end.number = count.get();
        assert!(end.number > 0);
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        end
    }

    fn is_late(&self) -> bool {
        let paths = git(&self.place, &["ls-tree", "-r", "--name-only", LEDGER]);
        paths.contains("tombstones/") && fs::exists(&self.note).unwrap()
    }

    /// Does this once at that moment.
    fn then(self, act: impl FnOnce() + 'static) -> Box<dyn FnMut()> {
        let (mut requests, mut act) = (0, Some(act));
        Box::new(move || {
            requests += usize::from(act.is_some() && self.is_late());
            if requests == self.number
                && let Some(act) = act.take()
            {
                act();
            }
        })
    }
}

/// A `sync` in a thread of its own that ends once it has noted that the remote has the transcript. The remote keeps its push
/// until there is a file `go-<number>`, and this returns when the push is there.
fn sender(one: &Fixture, number: usize) -> JoinHandle<()> {
    let code = one.code.clone();
    let sender = std::thread::spawn(move || {
        let mut machine = Disturbed::new(&code);
        machine.ends_after_writing = Some("/state/purging/");
        // The remote says no to whoever comes second with the same commit. One that does not hear it cannot know.
        machine.loses = Some((" push ", 0, Lost::Killed));
        run_on(&["sync", "origin"], &mut machine);
    });
    waits_for(&one.dir.at(&format!("at-work-{number}")));
    sender
}

// REQ-PRIV-002, REQ-STORE-007: two `sync`s of one clone have decided to send the session again when a person purges it in that clone.
// The remote had it before, so the file names the very commit that both send, and nothing but the stamp of the entry tells the
// purge that the remote has it since its last look. Each of the two ends right after its note.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn two_senders_and_a_purge_do_not_lose_the_remote() {
    let two = Two::sharing("all", gits()[0].clone());
    let one = &two.a;
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    // Somebody deleted it there.
    let name = crate::sync::session_name(SESSION);
    let sent = git(&two.remote, &["rev-parse", &name]);
    git(&two.remote, &["update-ref", "-d", &name]);
    let end = End::of(&two, one);
    let at = one.dir.at("");
    two.hook(
        "update",
        &format!(
            "case \"$1 $3\" in *' {zeros}') ;; refs/register/sessions/*) for n in 1 2; do if mkdir \"{at}/at-work-$n\" 2>/dev/null; then {waits}; break; fi; done;; esac",
            zeros = "0".repeat(sent.trim().len()),
            waits = hook_waits(&format!("{at}/go-$n")),
        ),
    );
    let senders = [(1, sender(one, 1)), (2, sender(one, 2))];
    let (place, note, go) = (two.remote.clone(), one.note(SESSION), one.dir.at("go-"));
    let mut machine = two.machine(one);
    machine.before_lock = Some(end.then(move || {
        assert!(!has_session(&place), "it was not the last look");
        for (number, sender) in senders {
            let before = fs::read(&note).unwrap();
            fs::write(format!("{go}{number}"), "").unwrap();
            sender.join().unwrap();
            assert_ne!(fs::read(&note).unwrap(), before, "it noted nothing");
        }
        assert_eq!(git(&place, &["rev-parse", &name]), sent);
    }));
    let done = purge_on(&mut machine, SESSION, 0);
    drop(machine);
    assert_eq!(results(&done), ended("origin", "done"));
    assert!(!has_session(&two.remote));
    one.sync_is_rid(&two);
}

// REQ-PRIV-002, DECISIONS D75: the push lands after the purge has asked the remote for the last time and before it has thought
// about the answer. The stamp counts that the file had before the question: with the one from after it, the answer would seem
// to be about the push.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn a_push_that_is_noted_during_the_last_look_is_seen() {
    let two = Two::sharing("all", gits()[0].clone());
    let one = &two.a;
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    // Somebody deleted it there, so the clone sends it again, and the file names that commit already.
    let name = crate::sync::session_name(SESSION);
    git(&two.remote, &["update-ref", "-d", &name]);
    let at = one.dir.at("");
    two.hook(
        "update",
        &format!(
            "case \"$1\" in refs/register/sessions/*) if mkdir \"{at}/at-work-1\" 2>/dev/null; then {waits}; fi;; esac",
            waits = hook_waits(&format!("{at}/go-1")),
        ),
    );
    let mut sender = Some(sender(one, 1));
    let end = End {
        place: two.remote.clone(),
        note: one.note(SESSION),
        number: 1,
    };
    let go = one.dir.at("go-1");
    let mut machine = two.machine(one);
    machine.after_look = Some(Box::new(move || {
        if end.is_late()
            && let Some(sender) = sender.take()
        {
            assert!(!has_session(&end.place));
            let before = fs::read(&end.note).unwrap();
            fs::write(&go, "").unwrap();
            sender.join().unwrap();
            assert_ne!(fs::read(&end.note).unwrap(), before, "it noted nothing");
            assert!(has_session(&end.place));
        }
    }));
    let done = purge_on(&mut machine, SESSION, 0);
    drop(machine);
    assert!(fs::exists(one.dir.at("go-1")).unwrap());
    assert_eq!(results(&done), ended("origin", "done"));
    assert!(!has_session(&two.remote));
    one.sync_is_rid(&two);
}

// REQ-PRIV-002, REQ-SYNC-006, DECISIONS D75: `sync --restore` puts transcripts back that a remote lost, and a purge of the same
// clone runs to its end meanwhile. It asks after its push like every other sender, whether the consent is still there or not.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn a_restore_asks_after_its_push_too() {
    for is_withdrawn in [false, true] {
        let two = Two::sharing("all", gits()[0].clone());
        let one = &two.a;
        one.did(SESSION, MARKER, 1, "HEAD");
        two.sync(one, &[], 0);
        for (name, _) in two.refs() {
            git(&two.remote, &["update-ref", "-d", &name]);
        }
        let code = one.code.clone();
        let mut machine = two.machine(one);
        let command = ["sync", "--restore", "origin"];
        let names = "refs/register/sessions/*";
        let ran = crossed_at(names, &two, one, &command, &mut machine, move || {
            assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
            if is_withdrawn {
                run_on(&["share", "origin", "none"], real(&code));
            }
        });
        drop(machine);
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        // The purge was over, so the file is written anew and names the remote. Without a consent it stays until a person purges.
        assert_eq!(ran.status, 2 * u8::from(is_withdrawn), "{ran:?}");
        assert_eq!(has_session(&two.remote), is_withdrawn);
        assert_eq!(one.waits(SESSION).len(), usize::from(is_withdrawn));
        if is_withdrawn {
            assert!(ran.err.contains("'gitregister purge codex:1'"), "{ran:?}");
            two.purge(one, 0);
        }
        one.sync_is_rid(&two);
    }
}

impl Fixture {
    /// Checks that the next `sync` finds nothing of the only session here, and that it is nowhere.
    #[track_caller]
    fn sync_is_rid(&self, two: &Two) {
        let ran = two.run(self, &["sync"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(!has_session(&two.remote));
        self.is_rid_of_all();
    }
}

// REQ-PRIV-002: the remote took the transcript while a purge ran here, and nobody hears of it: Git was killed, or the connection was
// gone. The push can have landed, so the sender asks all the same and the remote is in the file.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn a_push_without_an_answer_is_asked_about_too() {
    for lost in [Lost::Killed, Lost::Silent, Lost::Briefly, Lost::Away] {
        let two = about_to_send(true);
        let one = &two.a;
        let mut machine = two.machine(one);
        machine.loses = Some((" push ", 0, lost));
        let code = one.code.clone();
        let ran = sync_crossed_by(&two, one, &mut machine, move || {
            assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
        });
        drop(machine);
        if lost == Lost::Away {
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(has_session(&two.remote));
            assert_eq!(one.waits(SESSION), waiting("origin", "unreachable"));
        } else {
            // The remote answers again, and the same run deletes it.
            // What the remote said of the push is not known in this run, when it did not answer the question about it either.
            let is_told = if lost == Lost::Briefly { 2 } else { 0 };
            assert_eq!(ran.status, is_told, "{ran:?}");
            assert!(!has_session(&two.remote));
        }
        one.sync_is_rid(&two);
    }
}

// REQ-PRIV-002: what a remote refuses is pushed once more (DECISIONS D45), and that push can be the one without an answer.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn a_second_push_without_an_answer_is_asked_about_too() {
    for lost in [Lost::Silent, Lost::Away] {
        let two = about_to_send(true);
        let one = &two.a;
        let once = one.dir.at("refuses-once");
        fs::write(&once, "").unwrap();
        let code = one.code.clone();
        let mut machine = two.machine(one);
        machine.loses = Some((" push ", 1, lost));
        let ran = sync_crossed_by(&two, one, &mut machine, move || {
            assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
        });
        assert!(machine.loses.is_none() && !fs::exists(once).unwrap());
        drop(machine);
        let is_away = lost == Lost::Away;
        assert_eq!(ran.status, if is_away { 2 } else { 0 }, "{ran:?}");
        assert_eq!(has_session(&two.remote), is_away);
        if is_away {
            assert_eq!(one.waits(SESSION), waiting("origin", "unreachable"));
        }
        one.sync_is_rid(&two);
    }
}

// REQ-PRIV-002: without a purge such a push leaves nothing behind, and one that certainly did not land is not noted.
#[test]
fn only_what_can_have_landed_is_noted() {
    let two = about_to_send(true);
    let one = &two.a;
    let mut machine = two.machine(one);
    machine.loses = Some((" push ", 0, Lost::Away));
    assert_eq!(run_on(&["sync", "origin"], &mut machine).status, 2);
    drop(machine);
    assert_eq!(one.names("state/purging"), [""; 0]);
    two.sync(one, &[], 0);

    // The remote says no, and the purge has finished before that.
    let two = about_to_send(true);
    let one = &two.a;
    let code = one.code.clone();
    let mut machine = two.machine(one);
    let refuses = one.dir.at("refuses");
    let no = refuses.clone();
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    machine.before_write = Some(Box::new(move |path| {
        seen.set(seen.get() + usize::from(path.contains("/state/purging/")));
    }));
    let ran = sync_crossed_by(&two, one, &mut machine, move || {
        assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
        fs::write(no, "").unwrap();
    });
    drop(machine);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert!(!has_session(&two.remote));
    assert_eq!(count.get(), 0);
    fs::remove_file(refuses).unwrap();
    one.sync_is_rid(&two);
}

// REQ-PRIV-002, REQ-NFR-007: a newer gitregister purged the session and its file is there, or the file cannot be written. The sender
// cannot note what it sent, so it deletes it in the same run, says why, and leaves the file as it is.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn what_cannot_be_noted_is_deleted_at_once() {
    let newer = br#"{"t":"purging","v":9}"#;
    let ways = [
        (true, None),
        (true, Some(Lost::Killed)),
        (true, Some(Lost::Briefly)),
        (false, None),
    ];
    for (is_newer, lost) in ways {
        let two = about_to_send(true);
        let one = &two.a;
        let mut machine = two.machine(one);
        machine.loses = lost.map(|lost| (" push ", 0, lost));
        machine.unwritten = (!is_newer).then_some("/state/purging/");
        let (code, note) = (one.code.clone(), one.note(SESSION));
        let ran = sync_crossed_by(&two, one, &mut machine, move || {
            assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
            if is_newer {
                crate::write(&note, newer);
            }
        });
        drop(machine);
        assert!(!has_session(&two.remote), "{ran:?}");
        assert_eq!(two.tombstones().len(), 1);
        assert_eq!(ran.status, 0, "{ran:?}");
        let said = "codex:1 was purged here while its transcript was on the way there";
        assert!(ran.err.contains(said), "{ran:?}");
        assert_eq!(ran.err.contains("newer gitregister"), is_newer);
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        if is_newer {
            assert_eq!(fs::read(one.note(SESSION)).unwrap(), newer);
            fs::remove_file(one.note(SESSION)).unwrap();
        }
        one.sync_is_rid(&two);
    }
}

// REQ-PRIV-002: what a purge saw of a remote says nothing any more when the store has another ledger of it by the time that the end
// is noted. Then it looks again (ARCHITECTURE section 5.6, "When a remote leaves the file").
#[test]
fn a_look_counts_while_the_copy_of_the_ledger_stays() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    let end = End::of(&two, one);
    let looks = |machine: &Disturbed| {
        let looks = machine.git.iter().filter(|git| git.contains("ls-remote"));
        looks.count()
    };
    let mut counts = Vec::new();
    for is_moved in [false, true] {
        let (a, b, store) = (one.code.clone(), two.b.code.clone(), one.store());
        let (from, to) = (one.register(), one.dir.at("saved"));
        let mut machine = two.machine(one);
        machine.before_lock = Some(end.clone().then(move || {
            if is_moved {
                let was = git(&store, &["rev-parse", KEPT_LEDGER]);
                run_on(&["sync", "origin"], real(&b));
                // It ends when the copy has moved: the ledger was fetched before.
                let mut other = Disturbed::new(&a);
                other.at_write = Some((2, Fault::EndsAfter));
                run_on(&["fetch", "origin"], &mut other);
                assert_ne!(git(&store, &["rev-parse", KEPT_LEDGER]), was);
            }
        }));
        if !is_moved {
            crate::copy(&from, &to);
            crate::copy(&two.remote, &one.dir.at("saved.git"));
        }
        let done = match is_moved {
            true => purge_after_a_cut_merge(&mut machine, SESSION),
            false => purge_on(&mut machine, SESSION, 0),
        };
        counts.push(looks(&machine));
        drop(machine);
        assert_eq!(results(&done), ended("origin", "done"));
        if !is_moved {
            crate::copy(&to, &from);
            crate::copy(&one.dir.at("saved.git"), &two.remote);
            two.b.did("codex:9", "quagga", 1, "HEAD");
        }
    }
    assert_eq!(counts[1], counts[0] + 1);
}
