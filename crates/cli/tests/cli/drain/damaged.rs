//! State files after a power cut (DECISIONS D39): nobody waited until they were on the disk, so any of them can be missing,
//! empty, cut short, full of zeros, or as it was before. Then it is made again, and what a drain finds is the same.

use std::fs;

use super::{CLAUDE, CLAUDE_ID, another_prompt, claude, name};
use crate::Fixture;
use crate::copy;
use crate::disturbed::Disturbed;

/// What can be on the disk in place of `new`, which took the place of `old`.
fn after_a_power_cut(old: &[u8], new: &[u8]) -> Vec<(&'static str, Option<Vec<u8>>)> {
    vec![
        ("missing", None),
        ("empty", Some(Vec::new())),
        ("cut short", Some(new[..new.len() / 2].to_vec())),
        ("without its end", Some(new[..new.len() - 1].to_vec())),
        ("zeros", Some(vec![0; new.len()])),
        ("as before", Some(old.to_vec())),
    ]
}

fn put(path: &str, content: Option<Vec<u8>>) {
    match content {
        Some(content) => fs::write(path, content).unwrap(),
        None => fs::remove_file(path).unwrap(),
    }
}

// REQ-STORE-007, REQ-CAPTURE-005: with one event more, for a transcript that grew or did not, by a drain and by `import`.
#[test]
fn a_state_file_after_a_power_cut_is_made_again() {
    let fixture = Fixture::with_store("sha1");
    let (session, register) = (claude(CLAUDE_ID), fixture.register());
    let grown = [CLAUDE, &another_prompt("And the hedge.")].concat();
    let whole = [&grown, &another_prompt("And the gate.")[..]].concat();
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let drain = |number| {
        fixture.stop(number, &session, &transcript);
        fixture.drain_with(&mut Disturbed::new(&fixture.code));
    };
    let paths = super::all_states(&session).map(|name| format!("{register}/state/{name}"));
    drain(1);
    let old = paths.clone().map(|path| fs::read(path).unwrap());
    fixture.place("p/s.jsonl", &grown);
    drain(2);
    let new = paths.clone().map(|path| fs::read(path).unwrap());
    let cut = fixture.dir.at("cut");
    copy(&register, &cut);

    for text in [&grown, &whole] {
        fixture.place("p/s.jsonl", text);
        let mut expected = None;
        // The first time without damage.
        let mut damages = vec![(0, "whole", Some(new[0].clone()))];
        for (at, (old, new)) in old.iter().zip(&new).enumerate() {
            let of = after_a_power_cut(old, new);
            damages.extend(of.into_iter().map(|(what, bytes)| (at, what, bytes)));
        }
        for (at, what, bytes) in damages {
            copy(&cut, &register);
            put(&paths[at], bytes.clone());
            drain(3);
            let states = paths.clone().map(|path| fs::read(path).unwrap());
            let found = (fixture.refs(), states, fixture.queued(), fixture.log());
            let expected = expected.get_or_insert_with(|| {
                assert_eq!(fixture.stored(&session), [text.as_str()]);
                found.clone()
            });
            assert!(found == *expected, "{what}: {}", paths[at]);

            // `import` reads the first of them too.
            if at != 0 {
                continue;
            }
            copy(&cut, &register);
            put(&paths[at], bytes);
            let ran = fixture.run(&["import", &transcript]);
            assert_eq!(ran.status, 0, "{what}: {}", ran.err);
            assert_eq!(fixture.stored(&session), [text.as_str()], "{what}");
            assert_eq!(fixture.current(&session).len(), 1, "{what}");
        }
    }
}

// REQ-CAPTURE-008: without the count of the tries an event is tried again, and never set aside too early.
#[test]
fn a_count_of_tries_after_a_power_cut_begins_again() {
    let fixture = Fixture::with_store("sha1");
    let tried = format!("{}/state/tried", fixture.register());
    let drain = || fixture.drain_with(&mut Disturbed::new(&fixture.code));
    fixture.stop(1, &claude("gone"), &fixture.of_agent("p/gone"));
    drain();
    let old = fs::read(&tried).unwrap();
    drain();
    let new = fs::read(&tried).unwrap();
    let cut = fixture.dir.at("cut");
    copy(&fixture.register(), &cut);
    for (what, content) in after_a_power_cut(&old, &new) {
        copy(&cut, &fixture.register());
        // The last try was counted before the power went, or not at all.
        let left = 3 - usize::from(what == "as before");
        put(&tried, content);
        for _ in 1..left {
            drain();
            assert_eq!(fixture.queued(), [name(1)], "{what}");
        }
        drain();
        assert_eq!(fixture.names("events/failed"), [name(1)], "{what}");
    }
}
