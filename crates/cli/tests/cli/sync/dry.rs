//! `sync --dry-run` says what a run then does, and writes nothing (REQ-SYNC-003).

use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::make::link;

/// What both documents have to say in the same words.
fn compared(one: &Json) -> Vec<Json> {
    let names = [
        "level",
        "urls",
        "headsNotHere",
        "isShallow",
        "records",
        "transcripts",
        "refs",
        "held",
    ];
    names.map(|name| one.get(name).unwrap().clone()).to_vec()
}

/// Every ref and every state file of a clone, and every ref of the remote.
fn state(two: &Two, of: &Fixture) -> impl PartialEq + std::fmt::Debug {
    let states = everything(&format!("{}/state", of.register()));
    let config = fs::read(format!("{}/.git/config", of.code)).unwrap();
    (
        refs(&of.store(), "refs/"),
        states,
        config,
        refs(&two.remote, "refs/"),
        refs(&of.code, "refs/"),
    )
}

#[track_caller]
fn the_same(two: &Two, of: &Fixture, more: &[&str]) -> (Json, Json) {
    let before = state(two, of);
    let dry = two.sync(of, &[&["--dry-run"], more].concat(), 0);
    assert_eq!(state(two, of), before);
    let run = two.sync(of, more, 0);
    assert_eq!(compared(&dry), compared(&run));
    let published = match text(&run, "published").as_str() {
        "done" => "not sent".to_string(),
        other => other.to_string(),
    };
    assert_eq!(text(&dry, "published"), published);
    (dry, run)
}

// REQ-SYNC-003: at both levels, with things to send, to hold back, to receive and to remove.
#[test]
fn a_dry_run_says_what_a_run_does() {
    for git_program in gits() {
        for level in ["ledger", "all"] {
            let two = Two::sharing(level, git_program.clone());
            two.a.did("codex:1", "one", 1, "HEAD");
            two.a.did("codex:2", "two", 1, "HEAD");
            two.a.ok(&["private", "codex:2"]);
            two.a.committed("local");
            two.a.did("codex:3", "three", 1, "HEAD");
            let (dry, _) = the_same(&two, &two.a, &[]);
            assert_eq!(sent(&dry), [1, 1, 0, 0]);

            // The other clone has something to take and something to give.
            two.b.did("codex:4", "four", 1, "HEAD");
            let (dry, run) = the_same(&two, &two.b, &[]);
            assert_eq!(text(&dry, "fetched"), "merged");
            assert_eq!(dry.get("arrived"), run.get("arrived"));
            assert_eq!(sent(&dry), [1, 1, 0, 0]);

            // Nothing is left to do, and a newer state replaces what the remote has.
            two.sync(&two.a, &[], 0);
            the_same(&two, &two.a, &[]);
            two.a.did("codex:1", "one", 2, "HEAD~1");
            let (dry, _) = the_same(&two, &two.a, &[]);
            assert_eq!(transcripts(&dry).len(), usize::from(level == "all"));
        }
    }
}

// REQ-SYNC-003: a remote that nothing is shared with, and one that somebody has to look at, are left as they are too.
#[test]
fn a_dry_run_writes_nothing_about_a_remote_that_is_not_done() {
    let two = Two::new(gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    the_same(&two, &two.a, &[]);
    for one in [&two.a, &two.b] {
        one.ok(&["share", "origin", "all"]);
    }
    two.sync(&two.a, &[], 0);
    git(&two.remote, &["update-ref", "-d", LEDGER_REF]);
    let before = state(&two, &two.a);
    let one = two.sync(&two.a, &["--dry-run"], 2);
    assert_eq!(ends(&one), as_ends("missing", "not tried"));
    assert_eq!(state(&two, &two.a), before);
}

// REQ-SYNC-003, REQ-CAPTURE-009: what waits in the queue is taken in first, so the list has what the run then sends.
#[test]
fn a_dry_run_takes_in_what_waits() {
    let two = Two::sharing("all", gits()[0].clone());
    let session = claude(CLAUDE_ID);
    let transcript = two.a.place("p/s.jsonl", CLAUDE);
    two.a.ok(&["link", "HEAD", session.as_str()]);
    // The transcript is of another directory, so the user has to say that it may go.
    two.a.ok(&["allow", session.as_str()]);
    two.a.stop(1, &session, &transcript);
    // Not the stand-in: it takes the writes of a drain only from the command `drain`.
    let on_host = |more: &[&str]| {
        let ran = run_on(
            &[&["sync", "origin", "--json"], more].concat(),
            real(&two.a.code),
        );
        assert_eq!(ran.status, 0, "{}", ran.err);
        about(&ran, "origin")
    };
    let dry = on_host(&["--dry-run"]);
    assert_eq!(two.a.queued(), [""; 0]);
    assert_eq!(
        (transcripts(&dry), sent(&dry)),
        (vec![session.as_str().into()], [1, 1, 0, 0])
    );
    assert!(two.refs().is_empty());
    let run = on_host(&[]);
    assert_eq!(compared(&dry), compared(&run));
}

// REQ-SYNC-003, REQ-SYNC-005: a connection that is cut while a transcript comes is remembered by a run and not by a dry run.
#[test]
fn a_dry_run_remembers_no_connection_that_was_cut() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    // Only a transcript that this clone captured too is asked for.
    two.b.did("codex:1", "other", 2, "HEAD");
    let (cut, seen) = (two.b.dir.at("cut"), two.b.dir.at("seen"));
    let at = two.b.dir.at("at");
    // The look, the ledger, and then the transcript.
    fs::write(&at, "3").unwrap();
    let script = format!(
        "echo x >> '{seen}'; [ $(wc -l < '{seen}') -eq $(cat '{at}') ] && exit 1\nexec git-upload-pack \"$@\""
    );
    two.b.script(&cut, &script);
    git(&two.b.code, &["config", "remote.origin.uploadpack", &cut]);
    let before = state(&two, &two.b);
    let one = two.sync(&two.b, &["--dry-run"], 2);
    assert_eq!(text(&one, "published"), "not tried");
    assert_eq!((state(&two, &two.b), two.b.error()), (before, None));
    // The dry run left the commit of the ledger in the store, so the run looks once more when it has fetched it (DECISIONS D93).
    fs::write(&at, "4").unwrap();
    fs::remove_file(&seen).unwrap();
    let one = two.sync(&two.b, &[], 2);
    assert_eq!(ends(&one), as_ends("merged", "not tried"), "{one:?}");
    assert_eq!(two.b.error(), Some("incomplete"));
}

// REQ-SYNC-003, REQ-SYNC-007: a run that names a remote enables it for the runs without a name, and a dry run does not.
#[test]
fn a_dry_run_enables_no_remote() {
    let two = Two::new(gits()[0].clone());
    two.plant(None, &[link(1, 1, 0)]);
    let (dry, _) = the_same(&two, &two.a, &[]);
    assert_eq!(text(&dry, "fetched"), "merged");
    let ran = two.run(&two.a, &["sync", "--json"]);
    assert_eq!(list(&ran.json(), "remotes").len(), 1);
}

// REQ-SYNC-003, REQ-SYNC-006: the name of the remote got other letters, and its state went with it. A dry run knows what was accepted
// under the old name, and leaves it there for the run.
#[test]
fn a_dry_run_moves_nothing_of_a_remote_with_other_letters() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    for name in ["remote", "register"] {
        let (old, new) = (format!("{name}.origin"), format!("{name}.Origin"));
        git(&two.a.code, &["config", "--rename-section", &old, &new]);
    }
    let states = format!("{}/state/remotes", two.a.register());
    if !fs::exists(format!("{states}/Origin")).unwrap() {
        // This file system has both names.
        return;
    }
    fs::rename(format!("{states}/origin"), format!("{states}/Origin")).unwrap();
    // What the store has under the old name is not fetched again, and stays under it.
    let before = state(&two, &two.a);
    let mut machine = two.machine(&two.a);
    let ran = run_on(&["sync", "Origin", "--dry-run", "--json"], &mut machine);
    assert_eq!(ends(&about(&ran, "Origin")).0, "unchanged", "{}", ran.err);
    let is_fetch = |line: &&String| line.contains(" fetch ") && line.contains(LEDGER_REF);
    assert_eq!(machine.git.iter().find(is_fetch), None);
    assert_eq!(state(&two, &two.a), before);
    // The history was replaced, and what was accepted says so.
    two.plant(None, &[link(1, 1, 0)]);
    fs::remove_file(format!("{states}/Origin/trusted")).unwrap();
    fs::write(format!("{states}/Origin/trusted"), "x").unwrap();
    let before = state(&two, &two.a);
    let run = |more: &[&str]| {
        let ran = two.run(&two.a, &[&["sync", "Origin", "--json"], more].concat());
        about(&ran, "Origin")
    };
    let dry = run(&["--dry-run"]);
    assert_eq!(state(&two, &two.a), before);
    let one = run(&[]);
    assert_eq!(ends(&dry), ends(&one));
    assert_eq!(dry.get("error"), one.get("error"));
    let names = refs(&two.a.store(), "refs/register/remotes/");
    assert!(names.iter().all(|(name, _)| name.contains("/Origin/")));
}
