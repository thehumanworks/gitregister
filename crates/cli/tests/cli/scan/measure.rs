//! The measurement of a scan (REQ-NFR-004): 300 transcripts, of which some are of this repository. How many commands of Git it runs is
//! checked each time. How long it takes is a number to read:
//!
//! `cargo test --release -p gitregister --test cli scan::measure -- --nocapture`

use std::time::Instant;

use super::decided::amend;
use super::{number, rollout};
use crate::drain::commits::link;
use crate::drain::{CODEX, CODEX_ID, codex};
use crate::{Fixture, run_on};

const FILES: usize = 300;

/// The ID of a thread.
fn thread(number: usize) -> String {
    format!("{number:08}{}", &CODEX_ID[8..])
}

/// Scans a repository in which so many of the transcripts are of sessions that worked here, each with a commit. Gives the commands of
/// Git of the first scan and of the second one.
fn scans(own: usize) -> [usize; 2] {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let mut commits = Vec::new();
    for number in 0..FILES {
        let text = CODEX.replace(CODEX_ID, &thread(number));
        let text = match number < own {
            true => {
                // One commit a second, and each session shows its own.
                let commit = fixture.commit(12, &[&format!("f{number}")]);
                let text = fixture.told(&text, &commit);
                commits.push(commit);
                text
            }
            false => text,
        };
        fixture.place_at(&rollout(&thread(number)), 700, text);
    }
    let mut counts = [0; 2];
    for (turn, count) in counts.iter_mut().enumerate() {
        let mut machine = fixture.scanner();
        let start = Instant::now();
        let ran = run_on(&["scan", "--json"], &mut machine);
        let took = start.elapsed().as_millis();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let document = ran.json();
        assert_eq!(number(&document, "files.opened"), FILES as u64);
        assert_eq!(
            number(&document, "sessions.elsewhere"),
            (FILES - own) as u64
        );
        let expected = if turn == 0 { own as u64 } else { 0 };
        assert_eq!(number(&document, "sessions.captured"), expected);
        println!(
            "{FILES} transcripts, {own} of this repository, scan {}: {took} ms, {} commands of Git with {} ms",
            turn + 1,
            machine.git.len(),
            machine.in_git.as_millis()
        );
        *count = machine.git.len();
    }
    for (number, commit) in commits.iter().enumerate() {
        let made = link(codex(&thread(number)), "agent", &["scan", "tool-commit"]);
        assert_eq!(fixture.links(commit), [made], "{number}");
    }
    counts
}

// REQ-NFR-004, REQ-CAPTURE-007: with ten times as many sessions a scan runs no command of Git more.
#[test]
fn the_commands_of_git_do_not_grow_with_the_sessions() {
    let (few, many) = (scans(3), scans(30));
    assert_eq!(few, many);
}

/// Scans a repository with so many commits of a file that a session edited, of which each was amended. Gives the commands of Git.
fn scan_of_amends(count: u64) -> usize {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let mut pairs = Vec::new();
    for number in 0..count {
        let old = fixture.commit(100 + 10 * number, &["beds.txt"]);
        pairs.push((old, amend(&fixture, 105 + 10 * number)));
    }
    fixture.place_codex(CODEX.replace("/work/garden", &fixture.code));
    let mut machine = fixture.scanner();
    let ran = run_on(&["scan", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let document = ran.json();
    assert_eq!(number(&document, "commits.looked"), 2 * count);
    assert_eq!(number(&document, "commits.rewritten"), count);
    // Only the first commit and what took its place have the file as the session left it.
    let edited = || link(codex(CODEX_ID), "assisted", &["files:1", "scan"]);
    let followed = link(codex(CODEX_ID), "rewritten", &["rewrite:amend"]);
    for (number, (old, new)) in pairs.iter().enumerate() {
        let (of_old, of_new) = match number {
            0 => (vec![edited()], vec![edited(), followed.clone()]),
            _ => Default::default(),
        };
        assert_eq!(fixture.links(old), of_old, "{number}");
        assert_eq!(fixture.links(new), of_new, "{number}");
    }
    machine.git.len()
}

// REQ-NFR-004: the commits that were amended lie beside the line of the branch, and cost no question of their own.
#[test]
fn the_commands_of_git_do_not_grow_with_the_amends() {
    assert_eq!(scan_of_amends(2), scan_of_amends(8));
}
