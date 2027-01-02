//! A drain, an `import` and the paths in a file system that never answers, as that of a network that is gone. Every call that
//! would have waited there without an end is noted, and none may be made.

use std::fs;
use std::os::unix::fs::symlink;

use register_core::record::Scope;

use super::commits::made;
use super::waiting::at;
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, before_the_calls, claude, codex, name};
use crate::disturbed::Disturbed;
use crate::scope::claude_session;
use crate::{Fixture, git, run_on};

/// A repository, and a directory beside it that never answers when `silent` has it.
fn with_dead() -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let dead = fixture.dir.at("dead");
    fs::create_dir_all(format!("{dead}/deep")).unwrap();
    fs::write(format!("{dead}/x"), "x").unwrap();
    (fixture, dead)
}

/// A machine on which this place does not answer.
fn without(fixture: &Fixture, dead: &str) -> Disturbed {
    let mut machine = at(fixture, 90_000);
    machine.silent.push(dead.to_string());
    machine
}

/// Drains on such a machine, and finds that it asked for nothing there.
fn drain_without(fixture: &Fixture, dead: &str) {
    let mut machine = without(fixture, dead);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.waited, [""; 0]);
}

// REQ-CAPTURE-008, REQ-PRIV-004: a file that the session changed and that does not answer counts as one outside, by its name
// and also when a link in the worktree leads there or it is mounted there.
#[test]
fn a_changed_file_that_never_answers_is_outside() {
    let session = claude(CLAUDE_ID);
    for (place, link, file, scope) in [
        ("", "", "/x", Scope::Mixed),
        ("", "", "/gone/deep/x", Scope::Mixed),
        ("", "", "/deep/../x", Scope::Mixed),
        ("", "code/away", "", Scope::Mixed),
        ("", "code/away", "/deep/x", Scope::Mixed),
        ("code/mount", "", "/x", Scope::Mixed),
        // What is above such a place is not known.
        ("", "", "/../code/b", Scope::Mixed),
    ] {
        let (fixture, mut dead) = with_dead();
        if !place.is_empty() {
            dead = fixture.dir.at(place);
            fs::create_dir_all(&dead).unwrap();
        }
        let mut file = format!("{dead}{file}");
        if !link.is_empty() {
            let link = fixture.dir.at(link);
            symlink(&dead, &link).unwrap();
            file = file.replace(&dead, &link);
        }
        let inside = format!("{}/a", fixture.code);
        let text = claude_session(&fixture.code, &[&inside, &file, &file]);
        let transcript = fixture.place("p/s.jsonl", &text);
        fixture.stop(1, &session, &transcript);
        let mut machine = without(&fixture, &dead);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.waited, [""; 0], "{file}");
        assert_eq!(fixture.stored(&session), [text.as_str()], "{file}");
        assert_eq!(fixture.stated(&session).0, scope, "{file}");
        assert_eq!((fixture.queued(), fixture.log()), Default::default());

        let again = fixture.dir.at("again.jsonl");
        fs::write(&again, text.replace(CLAUDE_ID, CODEX_ID)).unwrap();
        let mut machine = without(&fixture, &dead);
        let ran = run_on(&["import", &again], &mut machine);
        assert_eq!((ran.status, machine.waited), (0, vec![]), "{file}");
        assert_eq!(fixture.stated(&claude(CODEX_ID)).0, scope, "{file}");
    }
}

// REQ-PRIV-004: whether a file that does not answer is excluded is known only when its name as it is written is. Otherwise
// nothing is stored, and it is tried again.
#[test]
fn an_exclusion_is_not_lost_because_a_file_never_answers() {
    let session = claude(CLAUDE_ID);
    let written = "DEAD/x";
    // The pathspec, the file, whether that is excluded by its name, and whether it is once everything answers.
    for (exclude, file, is_known, is_excluded) in [
        ("private", "LINK/x", false, true),
        ("private", written, false, false),
        ("DEAD", written, true, true),
        ("DEAD/*", "DEAD/x", true, true),
        // It is the pathspec that leads there.
        ("LINK/y", "CODE/a", false, false),
        ("LINK/x", "CODE/private/x", false, true),
    ] {
        let (fixture, dead) = with_dead();
        let private = format!("{}/private", fixture.code);
        fs::create_dir_all(&private).unwrap();
        fs::write(format!("{private}/x"), "x").unwrap();
        // Behind the place that does not answer is a way back into the repository.
        let link = format!("{dead}/back");
        symlink(&private, &link).unwrap();
        let real = |text: &str| {
            let text = text.replace("DEAD", &dead).replace("LINK", &link);
            text.replace("CODE", &fixture.code)
        };
        fixture.configure("register.exclude", &real(exclude));
        let inside = format!("{}/other", fixture.code);
        let text = claude_session(&fixture.code, &[&inside, &real(file)]);
        let transcript = fixture.place("p/s.jsonl", &text);
        fixture.stop(1, &session, &transcript);
        drain_without(&fixture, &dead);
        let what = format!("{exclude} {file}");
        assert_eq!(fixture.stored(&session), [""; 0], "{what}");
        assert_eq!(fixture.queued().is_empty(), is_known, "{what}");

        let imported = fixture.dir.at("import.jsonl");
        fs::write(&imported, text.replace(CLAUDE_ID, CODEX_ID)).unwrap();
        let mut machine = without(&fixture, &dead);
        let ran = run_on(&["import", &imported], &mut machine);
        assert_eq!(machine.waited, [""; 0], "{what}");
        assert_eq!(ran.status, if is_known { 0 } else { 2 }, "{what}");
        assert_eq!(ran.err.contains("register.exclude"), !is_known, "{what}");
        assert_eq!(fixture.stored(&claude(CODEX_ID)), [""; 0], "{what}");

        // It is there again.
        fixture.drain_with(&mut at(&fixture, 90_100));
        assert_eq!(fixture.stored(&session).is_empty(), is_excluded, "{what}");
        assert_eq!(fixture.queued(), [""; 0], "{what}");
    }
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: a transcript that does not answer waits as one that cannot be read, and what else is in the
// queue is captured.
#[test]
fn a_transcript_that_never_answers_holds_up_no_other() {
    let (first, second) = (claude(CLAUDE_ID), codex(CODEX_ID));
    // The transcript itself is there, or a link leads there: the file, the directory of the project or the folder.
    for link in [None, Some("p/s.jsonl"), Some("p"), Some("")] {
        let (fixture, dead) = with_dead();
        fs::create_dir(format!("{dead}/p")).unwrap();
        for file in ["s.jsonl", "p/s.jsonl"] {
            fs::write(format!("{dead}/{file}"), CLAUDE).unwrap();
        }
        let other = fixture.place("c/rollout-x.jsonl", CODEX);
        let folder = fixture.dir.at("home/.claude/projects");
        let mut transcript = format!("{folder}/p/s.jsonl");
        match link {
            None => transcript = format!("{dead}/s.jsonl"),
            Some(link) => {
                let link = format!("{folder}/{link}");
                let link = link.trim_end_matches('/');
                let (above, _) = link.rsplit_once('/').unwrap();
                fs::create_dir_all(above).unwrap();
                let _ = fs::remove_dir(link);
                let target = link.replace(&folder, &dead);
                symlink(target, link).unwrap();
            }
        }
        fixture.stop(1, &first, &transcript);
        fixture.stop(2, &second, &other);
        drain_without(&fixture, &dead);
        assert_eq!(fixture.stored(&second), [CODEX], "{link:?}");
        assert_eq!(fixture.stored(&first), [""; 0], "{link:?}");
        assert_eq!(fixture.queued(), [name(1)], "{link:?}");
        assert_eq!(fixture.names("events/failed"), [""; 0], "{link:?}");
    }
}

// REQ-CAPTURE-008: a worktree that does not answer is not asked what goes on in it, and the session elsewhere is captured.
#[test]
fn a_worktree_that_never_answers_holds_up_no_drain() {
    let (fixture, dead) = with_dead();
    let worktree = format!("{dead}/tree");
    let commit = fixture.commit(60, &["x"]);
    git(&fixture.code, &["worktree", "add", "-q", &worktree, "side"]);
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.queue(1, made(&worktree, 60, &commit, &[]));
    fixture.stop(2, &session, &transcript);
    drain_without(&fixture, &dead);
    assert_eq!(fixture.stored(&session), [CLAUDE]);
}

// REQ-CAPTURE-008: the drain looks for news of a session before it takes the lock, and for a session that only a marker names.
#[test]
fn the_look_for_a_named_session_does_not_wait() {
    let session = claude(CLAUDE_ID);
    let markers = [("claude-code", Some(CLAUDE_ID))];
    // Whether the transcript was found before, and what is a link to the place that is gone: the directory of the project,
    // or the file.
    for (was_found, is_directory) in [(true, true), (true, false), (false, true), (false, false)] {
        let (fixture, dead) = with_dead();
        let commit = fixture.commit(60, &["x"]);
        let text = fixture.told(CLAUDE, &commit);
        let file = format!("{CLAUDE_ID}.jsonl");
        let transcript = fixture.place(&format!("p/{file}"), before_the_calls(&text));
        let project = transcript.strip_suffix(&format!("/{file}")).unwrap();
        if was_found {
            fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
            fixture.drain_with(&mut at(&fixture, 61));
        }
        fs::write(format!("{dead}/{file}"), &text).unwrap();
        fs::remove_file(&transcript).unwrap();
        if is_directory {
            fs::remove_dir(project).unwrap();
            symlink(&dead, project).unwrap();
        } else {
            symlink(format!("{dead}/{file}"), &transcript).unwrap();
        }
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        let mut machine = at(&fixture, 70);
        machine.silent.push(dead.clone());
        fixture.drain_with(&mut machine);
        let what = format!("{was_found} {is_directory}");
        assert_eq!(machine.waited, [""; 0], "{what}");
        assert_eq!(fixture.queued(), [name(1)], "{what}");
        // What was captured before stays.
        assert_eq!(
            fixture.stored(&session).len(),
            usize::from(was_found),
            "{what}"
        );
    }
}

// REQ-CAPTURE-008, REQ-INST-002: a linked worktree that does not answer holds up no command that asks where the worktrees are.
#[test]
fn a_worktree_that_never_answers_holds_up_no_init() {
    let (fixture, dead) = with_dead();
    fixture.commit(60, &["x"]);
    let worktree = format!("{dead}/tree");
    git(&fixture.code, &["worktree", "add", "-q", &worktree, "side"]);
    fs::create_dir_all(fixture.dir.at("home/.claude")).unwrap();
    let mut machine = without(&fixture, &dead);
    machine.installs = true;
    let ran = run_on(&["init", "--agent", "claude-code"], &mut machine);
    assert_eq!((ran.status, machine.waited), (0, vec![]), "{}", ran.err);
    assert!(fs::exists(fixture.dir.at("home/.claude/settings.json")).unwrap());
}
