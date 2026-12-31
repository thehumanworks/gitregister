//! The question about every session that the store has, which finds the sub-sessions whose files are gone (ARCHITECTURE section 5.2,
//! "Not without its session"): what a damaged entry hides, and what becomes of the commit when there is no answer.

use std::fs;

use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
use register_host::{Limits, Store};
use register_kernel::names::LEDGER_REF;

use super::commits::BEGIN;
use super::scenarios::{Told, told_by_a_sub_session};
use super::waiting::at;
use super::{CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::disturbed::Fault;
use crate::plant::{git_with, object, point};
use crate::{Fixture, copy, git, real};

/// How an entry of the ledger is damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// It is no record.
    Words,
    /// Its object is not there.
    Missing,
    /// Git cannot read the object, and ends.
    Unreadable,
}

/// Damages the entry of a session in the ledger.
pub fn damage(fixture: &Fixture, session: &SessionKey, how: Damage) {
    let (store, id) = (fixture.store(), session.id().as_str());
    let directory = format!("sessions/{}/{id}/", &id[..2]);
    let printed = git(&store, &["ls-tree", LEDGER_REF, &directory]);
    let (facts, path) = printed.trim_end().split_once('\t').unwrap();
    let blob = facts.rsplit(' ').next().unwrap();
    let place = format!("{store}/objects/{}/{}", &blob[..2], &blob[2..]);
    match how {
        Damage::Words => {
            let words = object(&store, "blob", b"no record\n");
            // The directory with the other entry, and the two above it.
            let mut below = format!(
                "100644 blob {words}\t{}\n",
                path.rsplit('/').next().unwrap()
            );
            for (above, name) in [
                (format!("sessions/{}/", &id[..2]), id),
                ("sessions/".to_string(), &id[..2]),
                (String::new(), "sessions"),
            ] {
                let tree = git_with(&store, &["mktree"], below.as_bytes());
                let at = format!("{LEDGER_REF}:{above}");
                let others = git(&store, &["ls-tree", &at]);
                let others = others
                    .lines()
                    .filter(|line| !line.ends_with(&format!("\t{name}")));
                below = others.map(|line| format!("{line}\n")).collect();
                below += &format!("040000 tree {tree}\t{name}\n");
            }
            let tree = git_with(&store, &["mktree"], below.as_bytes());
            let head = git(&store, &["rev-parse", LEDGER_REF]);
            let ids = ["-c", "user.name=g", "-c", "user.email=g@localhost"];
            let args = ["commit-tree", "-p", head.trim_end(), "-m", "records", &tree];
            let commit = git_with(&store, &[&ids[..], &args[..]].concat(), b"");
            point(&store, LEDGER_REF, &commit);
        }
        Damage::Missing => fs::remove_file(place).unwrap(),
        Damage::Unreadable => {
            fs::remove_file(&place).unwrap();
            fs::write(place, b"no object").unwrap();
        }
    }
}

/// Whether the ledger links the commit to the session. Nothing else is read of it.
fn is_linked(fixture: &Fixture, commit: &CommitId, session: &SessionKey) -> bool {
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    let mut store = Store::new(&mut host, &layout, Limits::default());
    let head = store.ledger_head().unwrap().unwrap();
    let part = store.read_ledger_part(&head, std::slice::from_ref(commit), &[]);
    !part
        .unwrap()
        .ledger
        .pair(commit, session)
        .links()
        .is_empty()
}

/// The sub-session has made the commit, the store has it and two other sessions, and its file is gone.
fn stored_and_gone() -> Told {
    let told = told_by_a_sub_session();
    let fixture = &told.fixture;
    let transcript = fixture.place("c/s.jsonl", CODEX);
    let stop = spoke("/", BEGIN + 650, Phase::Stop, &codex(CODEX_ID), &transcript);
    fixture.queue(5, stop);
    fixture.drain_with(&mut at(fixture, 710));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.ledger().sessions().len(), 3);
    fs::remove_file(&told.files[1].0).unwrap();
    told
}

/// The turn of the main session ends once more, with nothing new.
fn stops(told: &Told, number: u64) {
    let (session, transcript) = (claude(CLAUDE_ID), &told.files[0].0);
    let stop = spoke(
        &told.fixture.code,
        BEGIN + 720,
        Phase::Stop,
        &session,
        transcript,
    );
    told.fixture.queue(number, stop);
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Not without its session"): the entry of another session is damaged. It hides
// that one and no other, so the commit has its link, also when the round has looked at the family for a turn that ended. The log
// says it once, although one more commit comes and the drain asks in a second round.
#[test]
fn a_damaged_entry_hides_only_itself() {
    for how in [Damage::Words, Damage::Missing, Damage::Unreadable] {
        for has_turn in [false, true] {
            let told = stored_and_gone();
            let fixture = &told.fixture;
            damage(fixture, &codex(CODEX_ID), how);
            if has_turn {
                stops(&told, 6);
            }
            fixture.queue_commit(7, told.seconds, &told.commit);
            let second = fixture.commit(603, &["y"]);
            fixture.queue_commit(8, 603, &second);
            let later = format!("{}/events/{}", fixture.register(), name(8));
            let event = fs::read(&later).unwrap();
            fs::remove_file(&later).unwrap();
            let mut machine = at(fixture, 730);
            machine.meanwhile = Some(Box::new(move || crate::write(&later, &event)));
            fixture.drain_with(&mut machine);
            let what = format!("{how:?} {has_turn} {}", fixture.log());
            assert!(is_linked(fixture, &told.commit, &told.maker), "{what}");
            assert_eq!(fixture.queued(), [""; 0], "{what}");
            assert_eq!(
                fixture.logged(),
                ["drain-link damaged sessions=1"],
                "{what}"
            );
            // Two rounds asked which files the first commit and the second one changed.
            let is_look = |command: &&String| command.starts_with("Code: git rev-list");
            assert_eq!(machine.git.iter().filter(is_look).count(), 2, "{what}");
        }
    }
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Not without its session"): one command of Git fails, whichever it is, or
// from one of them on the store has no objects. The commit has its link or is still there, and never goes without it. When all is
// well again the next drain links it.
#[test]
fn a_commit_never_goes_without_its_session_for_a_fault_of_git() {
    let told = stored_and_gone();
    let fixture = &told.fixture;
    fixture.queue_commit(7, told.seconds, &told.commit);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = at(fixture, 730);
    fixture.drain_with(&mut machine);
    assert!(is_linked(fixture, &told.commit, &told.maker));
    let (objects, away) = (
        format!("{}/objects", fixture.store()),
        fixture.dir.at("objects"),
    );
    let (mut linked, mut failed) = (0, 0);
    for (call, are_gone) in machine
        .of_git
        .iter()
        .flat_map(|call| [(*call, false), (*call, true)])
    {
        copy(&start, &register);
        let mut machine = at(fixture, 730);
        match are_gone {
            false => machine.fault = Some((call, Fault::Fails)),
            true => {
                let (objects, away) = (objects.clone(), away.clone());
                let leave = Box::new(move || fs::rename(&objects, &away).unwrap());
                machine.before_call = Some((call, leave));
            }
        }
        fixture.drain_with(&mut machine);
        if are_gone {
            let _ = fs::remove_dir_all(&objects);
            fs::rename(&away, &objects).unwrap();
        }
        let is_there = fixture.queued().contains(&name(7));
        let is_done = is_linked(fixture, &told.commit, &told.maker);
        let what = format!("{call} {are_gone} {}", fixture.log());
        assert!(is_there || is_done, "{what}");
        assert!(!fixture.log().contains("damaged"), "{what}");
        linked += usize::from(is_done);
        failed += usize::from(fixture.log().contains("drain-link git"));

        fixture.drain_with(&mut at(fixture, 740));
        assert!(is_linked(fixture, &told.commit, &told.maker), "{what}");
        assert_eq!(fixture.queued(), [""; 0], "{what}");
    }
    assert!(linked > 0 && failed > 0, "{linked} {failed}");
}
