//! Pi loads a file of its own. Only the program varies between installations.

use register_core::install::agent::{Agent, Event, Reason, add, programs, remove};
use register_core::install::{Change, Program, Removal};
use register_core::json::write_string;

use crate::{change, program};

const PI: Agent = Agent::Pi;

fn extension(path: &Program) -> String {
    change(add(None, PI, path))
}

// REQ-INST-002, REQ-INST-003, REQ-INST-004
#[test]
fn the_program_round_trips_and_can_move() {
    assert_eq!(
        PI.events(),
        [Event::SessionStart, Event::Stop, Event::SessionEnd]
    );
    let special = Program::at("/it's \"mine\"/\\x\r/é/__GITREGISTER_PROGRAM__").unwrap();
    let moved = program();
    for path in [special, Program::on_path()] {
        let file = extension(&path);
        let mut quoted = String::new();
        write_string(path.path().unwrap_or("gitregister"), &mut quoted);
        assert_eq!(file.matches(&quoted).count(), 1);
        assert!(file.contains("gitregister_bin"));
        let file = file.as_bytes();
        let ours = || Some(path.clone());
        assert_eq!(programs(file, PI), Ok([ours(), ours(), None, ours()]));
        assert_eq!(add(Some(file), PI, &path), Ok(Change::Unchanged));
        assert_eq!(
            add(Some(file), PI, &moved),
            Ok(Change::Write(extension(&moved).into_bytes()))
        );
        assert_eq!(remove(file, PI), Ok(Removal::Delete));
    }
}

// REQ-INST-002, REQ-INST-003, REQ-INST-004
#[test]
fn even_a_different_spelling_of_the_same_path_is_not_ours() {
    let original = extension(&program());
    for file in [
        Vec::new(),
        vec![0xff],
        format!(" {original}").into_bytes(),
        format!("{original} ").into_bytes(),
        original.replace("/opt/", r"\/opt/").into_bytes(),
        original.replace("/opt/", "relative/").into_bytes(),
        original
            .replace("/opt/", r#"/opt/" + "more/" + ""#)
            .into_bytes(),
    ] {
        assert_ne!(file, original.as_bytes());
        assert_eq!(
            add(Some(&file), PI, &program()),
            Err(Reason::SomebodysExtension)
        );
        assert_eq!(remove(&file, PI), Err(Reason::SomebodysExtension));
        assert_eq!(programs(&file, PI), Err(Reason::SomebodysExtension));
    }
}
