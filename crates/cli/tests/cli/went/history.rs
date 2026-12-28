//! The same for `blame`, `why`, `stats`, `export` and `resolve`. None of them is one of the commands that make a register, also not when
//! `resolve` has something to write (ARCHITECTURE section 4.1).

use std::cell::Cell;
use std::fs;
use std::rc::Rc;

use super::{NONE, Ran, Recorded, none_is_there, try_every_moment};
use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::{real, resolve, run_on};

/// `resolve --write` has a session to record here, and with `--accept-candidates` two.
const COMMANDS: [&[&str]; 12] = [
    &["blame", "f"],
    &["blame", "HEAD", "f", "--json"],
    &["why", "f:1"],
    &["why", "HEAD", "f:1", "--json"],
    &["stats"],
    &["stats", "--json"],
    &["export", "--format", "agent-trace"],
    &["resolve", "HEAD"],
    &["resolve", "HEAD", "--json"],
    &["resolve", "HEAD", "--write"],
    &[
        "resolve",
        "HEAD",
        "--write",
        "--accept-candidates",
        "--json",
    ],
    &["resolve", "HEAD", "--from", "topic", "--write"],
];

/// What a command says without a register.
fn none_for(arguments: &[&str]) -> Ran {
    let mut none = none_is_there();
    if arguments.contains(&"--json") {
        none.out = format!("{{\"error\":\"{NONE}\"}}\n");
    }
    none
}

// REQ-QUERY-003, REQ-QUERY-004, REQ-LINEAGE-005, REQ-STORE-001: where there is no register they say so and make none.
#[test]
fn blame_and_resolve_create_no_register() {
    let (fixture, ..) = resolve::fixture();
    real(&fixture.code).remove_register().unwrap();
    let before = fixture.everything();
    for arguments in COMMANDS {
        assert_eq!(fixture.run(arguments), none_for(arguments), "{arguments:?}");
        let is_there = fs::exists(fixture.register()).unwrap();
        assert!(!is_there && fixture.everything() == before, "{arguments:?}");
    }
}

// REQ-INST-004, REQ-INST-005: the register goes at whatever moment of them.
#[test]
fn blame_and_resolve_say_that_the_register_went() {
    std::thread::scope(|scope| {
        for arguments in COMMANDS {
            scope.spawn(move || {
                let (fixture, ..) = resolve::fixture();
                let recorded = Recorded::of(fixture, String::new());
                try_every_moment(&recorded, arguments);
            });
        }
    });
}

// REQ-INST-004, REQ-NFR-004: the register goes when the drain before them writes its first file.
#[test]
fn blame_and_resolve_after_a_drain_whose_register_went() {
    for arguments in COMMANDS {
        let (fixture, ..) = resolve::fixture();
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
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran, none_for(arguments), "{arguments:?}");
        let is_there = fs::exists(fixture.register()).unwrap();
        assert!(is_deleted.get() && !is_there, "{arguments:?}");
    }
}
