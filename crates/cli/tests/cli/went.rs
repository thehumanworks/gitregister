//! What a command says whose register somebody deletes while it works (ARCHITECTURE section 5.9).

mod history;
mod sharing;

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::{Fixture, Ran, copy, real, run_on};

/// A repository with two sessions in its register, one of them linked, and what a command is given.
struct Recorded {
    fixture: Fixture,
    register: String,
    /// A copy of the register.
    start: String,
    transcript: String,
}

const OTHER: &str = "0a1b2c3d-1c2d-4e3f-8a9b-0c1d2e3f4a5b";

impl Recorded {
    fn new() -> Recorded {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.ok(&["import", &transcript]);
        fixture.ok(&["link", "HEAD", &format!("claude-code:{CLAUDE_ID}")]);
        // The session goes on, so that there is something to import.
        let more = [CLAUDE, &another_prompt("Thank you.")].concat();
        let transcript = fixture.place("p/s.jsonl", &more);
        Recorded::of(fixture, transcript)
    }

    fn of(fixture: Fixture, transcript: String) -> Recorded {
        let register = fixture.register();
        fs::create_dir_all(format!("{register}/state")).unwrap();
        let start = fixture.dir.at("start");
        copy(&register, &start);
        Recorded {
            fixture,
            register,
            start,
            transcript,
        }
    }

    /// Runs a command on this register while somebody deletes it just before the call `at`.
    fn run(&self, arguments: &[&str], at: usize, git_goes_on: bool) -> (Ran, usize) {
        let _ = fs::remove_dir_all(&self.register);
        copy(&self.start, &self.register);
        if arguments[0] == "resume" {
            fs::write(format!("{}/state/paused", self.register), "").unwrap();
        }
        let (ran, calls, _) = run_while(&self.fixture, arguments, at, git_goes_on);
        (ran, calls)
    }

    /// The files in the register that a program of ours would have written there.
    fn own_files(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.register).into_iter().flatten();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name != "store.git").collect()
    }
}

/// Runs a command while somebody deletes the register just before its call `at`, and says how many calls it made and whether
/// there was a store to delete. On a filesystem without locks nothing keeps the two apart, so this can be anywhere. With
/// `git_goes_on` a Git that a drain had started makes the directories of its files again.
fn run_while(
    fixture: &Fixture,
    arguments: &[&str],
    at: usize,
    git_goes_on: bool,
) -> (Ran, usize, bool) {
    let mut machine = Disturbed::new(&fixture.code);
    (machine.without_locks, machine.starts) = (true, true);
    let was_there = Rc::new(Cell::new(None));
    let (found, code, store) = (Rc::clone(&was_there), fixture.code.clone(), fixture.store());
    let delete = Box::new(move || {
        found.set(Some(fs::exists(format!("{store}/HEAD")).unwrap()));
        real(&code).remove_register().unwrap();
        if git_goes_on {
            fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
        }
    });
    machine.before_call = Some((at, delete));
    let ran = run_on(arguments, &mut machine);
    assert_eq!(was_there.get().is_some(), at <= machine.calls);
    (ran, machine.calls, was_there.get() == Some(true))
}

/// What a command says without a register.
pub fn none_is_there() -> Ran {
    Ran {
        status: 2,
        out: String::new(),
        err: format!("gitregister: {NONE}\n"),
    }
}

pub const NONE: &str = "this repository has no register yet. Run 'gitregister init'.";

// REQ-INST-004, REQ-INST-005: at whatever moment of a command the register goes, the command says that there is none, with
// status 2, and nothing is there again. Before its first look at the register it says what it says where there never was one.
#[test]
fn a_command_whose_register_goes_says_that_there_is_none() {
    let session = &format!("claude-code:{CLAUDE_ID}");
    let other = &format!("claude-code:{OTHER}");
    let commands = [
        &["status"][..],
        &["status", "--json"],
        &["show", "HEAD"],
        &["show", session, "--json"],
        &["log"],
        &["log", "--json"],
        &["sessions"],
        &["transcript", session],
        &["verify"],
        &["verify", "--full"],
        &["repair"],
        &["pause"],
        &["resume"],
        &["private", session],
        &["allow", session],
        &["unlink", "HEAD", session],
        &["import"],
        &["link", "HEAD", other],
    ];
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                let recorded = Recorded::new();
                while let Some(command) = commands.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let mut arguments = command.to_vec();
                    if command[0] == "import" {
                        arguments.push(&recorded.transcript);
                    }
                    try_every_moment(&recorded, &arguments);
                }
            });
        }
    });
}

fn try_every_moment(recorded: &Recorded, arguments: &[&str]) {
    let is_json = arguments.contains(&"--json");
    let mut gone = none_is_there();
    if is_json {
        gone.out = format!("{{\"error\":\"{NONE}\"}}\n");
    }
    let without = Fixture::new("sha1").run(arguments);
    let creates = ["import", "link"].contains(&arguments[0]);
    let (_, calls) = recorded.run(arguments, usize::MAX, false);
    let mut said = 0;
    // One moment of a command that only reads is much like the next, so the two kinds of deletion take turns there.
    let has_lock = ["repair", "pause", "import", "link", "unlink"].contains(&arguments[0])
        || arguments.contains(&"--write");
    let moments = (1..=calls).flat_map(|at| [(at, false), (at, true)]);
    for (at, git_goes_on) in moments.filter(|(at, late)| has_lock || (at % 2 == 0) == *late) {
        let (ran, _) = recorded.run(arguments, at, git_goes_on);
        let place = format!("{arguments:?} {at} of {calls}: {ran:?}");
        let has_store = fs::exists(format!("{}/store.git/HEAD", recorded.register));
        if creates && has_store.unwrap() {
            // It had not looked yet, so it made one and did its work there.
            assert!(at < calls / 2 && ran.status == 0, "{place}");
            continue;
        }
        assert_eq!(recorded.own_files(), [""; 0], "{place}");
        if ran == gone {
            said += 1;
            continue;
        }
        // It cannot know that there was more than what it finds at its first look.
        let is_first_look = at <= 4 && (ran == without || git_goes_on);
        // What a log or an export wrote before stays, and its end says the same.
        let is_broken_off = ["log", "export"].contains(&arguments[0])
            && (ran.status, &ran.err) == (gone.status, &gone.err)
            && (!is_json || ran.out.contains(NONE));
        // A log that has told everything has nothing to take back.
        let is_whole = arguments[0] == "log" && ran.status == 0 && at + 3 > calls;
        assert!(is_first_look || is_broken_off || is_whole, "{place}");
    }
    assert!(said * 2 > calls, "{arguments:?}: {said} of {calls}");
}

// REQ-INST-004, REQ-INST-005: `import` and `link` make the register, and it goes again before they are done.
#[test]
fn a_command_that_loses_the_register_it_made_says_that_there_is_none() {
    let fixture = Fixture::new("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let session = format!("claude-code:{OTHER}");
    for arguments in [&["import", &transcript][..], &["link", "HEAD", &session]] {
        real(&fixture.code).remove_register().unwrap();
        let (ran, calls, _) = run_while(&fixture, arguments, usize::MAX, false);
        assert_eq!((ran.status, &*ran.err), (0, ""));
        let mut said = 0;
        for at in 1..=calls {
            real(&fixture.code).remove_register().unwrap();
            let (ran, _, was_there) = run_while(&fixture, arguments, at, false);
            let place = format!("{arguments:?} {at} of {calls}: {ran:?}");
            assert_eq!(
                fs::exists(fixture.register()).unwrap(),
                !was_there,
                "{place}"
            );
            if was_there {
                assert_eq!(ran, none_is_there(), "{place}");
                said += 1;
            } else {
                assert_eq!(ran.status, 0, "{place}");
            }
        }
        assert!(said > 3, "{arguments:?}: {said} of {calls}");
    }
}

// REQ-INST-004, REQ-NFR-004: the register goes while the drain before a query is at work. That something waits there would
// be wrong to say.
#[test]
fn nothing_waits_in_a_register_that_went() {
    for command in ["log", "sessions"] {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        (machine.without_locks, machine.drains) = (true, true);
        let (code, deleted) = (fixture.code.clone(), Rc::new(Cell::new(false)));
        let is_deleted = Rc::clone(&deleted);
        machine.before_write = Some(Box::new(move |_| {
            deleted.set(true);
            real(&code).remove_register().unwrap();
        }));
        assert_eq!(run_on(&[command], &mut machine), none_is_there());
        assert!(is_deleted.get() && !fs::exists(fixture.register()).unwrap());
    }
}

// REQ-INST-005: where nobody can tell whether there is a register, the command says why.
#[test]
fn without_a_repository_the_register_is_not_what_is_missing() {
    let fixture = Fixture::new("sha1");
    for command in ["log", "status", "sessions"] {
        let ran = run_on(&[command], real(fixture.dir.at("")));
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains("is not in a Git repository"), "{ran:?}");
    }
}

// REQ-LINK-009, REQ-INST-004: `unlink` has nothing to withdraw where nothing was recorded, and makes no register for it.
#[test]
fn unlink_creates_no_register() {
    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    let session = format!("claude-code:{CLAUDE_ID}");
    for arguments in [
        &["unlink", "HEAD", &session][..],
        &["unlink", "HEAD", CLAUDE_ID],
        &["unlink", "HEAD", &session, "--json"],
    ] {
        let ran = fixture.run(arguments);
        assert_eq!(ran.status, 2, "{ran:?}");
        assert_eq!(ran.err, none_is_there().err);
        assert!(fixture.everything() == before && !fs::exists(fixture.register()).unwrap());
    }
}
