//! A file with the events at the top, which no constant asks for today.

use super::add::add_at;
use super::remove::remove_at;
use crate::install::{Change, Program};
use crate::json::{Limits, parse};

use super::*;

fn added(file: Option<&[u8]>) -> Vec<u8> {
    let command = Agent::Codex.command(&Program::on_path());
    match add_at(file, None, &command) {
        Ok(Change::Write(new)) => new,
        other => panic!("{other:?}"),
    }
}

#[test]
fn without_a_key_the_events_are_at_the_top_and_go_again() {
    for file in [
        "{}",
        "{\n}",
        "{ }\n",
        "{\"Stop\": []}",
        "{\n  \"a\": 1\n}\n",
    ] {
        let new = added(Some(file.as_bytes()));
        let top = parse(&new, Limits::TRANSCRIPT_LINE).unwrap();
        for event in Event::ALL {
            let groups = top.get(event.name()).unwrap().as_array().unwrap();
            assert_eq!(groups.len(), 1, "{file}");
        }
        assert!(top.get("hooks").is_none());
        let old = Change::Write(file.as_bytes().to_vec());
        assert_eq!(remove_at(&new, None), Ok(old), "{file}");
    }
    assert!(added(None).starts_with(b"{\n  \"SessionStart\": [\n    {\n"));
    assert_eq!(remove_at(b"{}", None), Ok(Change::Unchanged));
}

#[test]
fn a_file_that_would_become_too_long_is_left_alone() {
    let mut file = b"{}".to_vec();
    file.resize(LIMITS.max_bytes, b' ');
    let too_long = Reason::NotJson(JsonError::TooLong(LIMITS.max_bytes));
    let program = Program::on_path();
    assert_eq!(
        add(Some(&file), Agent::Codex, &program),
        Err(too_long.clone())
    );
    file.push(b' ');
    assert_eq!(remove(&file, Agent::Codex), Err(too_long));
}
