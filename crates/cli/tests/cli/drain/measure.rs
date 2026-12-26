//! The measurement of a drain (REQ-NFR-004). It runs only on request, because its result is numbers to read:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli drain::measure -- --nocapture`

use std::time::Instant;

use register_cli::drain::{Purpose, drain};
use register_core::event::Phase;
use register_core::ids::SessionKey;
use register_core::record::Rewrite;

use super::CLAUDE;
use super::commits::{link, made};
use super::rewrites::replaced;
use super::{CLAUDE_ID, claude};
use crate::Fixture;
use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::import::key;
use crate::measure::large;

fn run(name: &str, fixture: &Fixture) {
    let layout = fixture.layout();
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let start = Instant::now();
    let done = drain(&mut &mut machine, &layout, Purpose::Queue);
    let took = start.elapsed().as_secs_f64() * 1000.0;
    let done = done.unwrap_or_else(|_| panic!("the drain stopped"));
    println!(
        "{name}: {took:.0} ms, of which {} commands of Git {:.0} ms and the writing of files {:.0} ms; {} rounds, at most {} bytes held",
        machine.git.len(),
        machine.in_git.as_secs_f64() * 1000.0,
        machine.in_writes.as_secs_f64() * 1000.0,
        done.rounds,
        done.most_held
    );
    assert_eq!(fixture.queued(), [""; 0]);
}

/// A repository of 10,000 commits, each of another file, with a session that edited two of the files.
fn long_history() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    let commits = (0..10_000).map(|number| (number, format!("d{}/f{number}", number % 100)));
    fixture.commit_all(commits);
    fixture
}

// REQ-NFR-004, REQ-LINK-008
#[test]
fn measure_commits() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let files = &["plan.txt", "beds/north.txt"];
    for commits in [1, 100] {
        let fixture = long_history();
        let made: Vec<_> = (0..commits)
            .map(|number| fixture.commit(20_030 + number, files))
            .collect();
        let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &made[0]));
        for (number, commit) in (1..).zip(&made) {
            fixture.queue_commit(number, 20_030 + commits, commit);
        }
        fixture.stop(500, &claude(CLAUDE_ID), &transcript);
        run(
            &format!("{commits} commits and a session in 10,000 commits"),
            &fixture,
        );
        assert_eq!(fixture.links(&made[0]).len(), 1);
        let program = |arguments: &str| {
            let mut took: Vec<f64> = (0..20)
                .map(|_| {
                    let start = Instant::now();
                    assert!(shell(arguments, &fixture.code, &path()).status.success());
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            took.sort_by(f64::total_cmp);
            println!(
                "{arguments}: {:.1} ms, the middle of 20, and {:.1} ms at best",
                took[10], took[0]
            );
        };
        // The same command of the program before readers drained, when there is one.
        if let Some(old) = std::env::var_os("GITREGISTER_BEFORE") {
            program(&format!("'{}' show HEAD", old.to_str().unwrap()));
        }
        program("\"$1\" show HEAD");
    }
}

// REQ-NFR-004, REQ-LINEAGE-001: what a rebase leaves, the events of the new commits and the one of the pairs. A session
// made each of the old commits.
#[test]
fn measure_rebase() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let files = &["plan.txt", "beds/north.txt"];
    for commits in [1, 100] {
        let fixture = long_history();
        let make = |from: u64| -> Vec<_> {
            let made = (0..commits).map(|number| fixture.commit(from + number, files));
            made.collect()
        };
        let old = make(20_030);
        let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &old[0]));
        let session = claude(CLAUDE_ID);
        for (number, commit) in (1..).zip(&old) {
            let markers = [("claude-code", Some(CLAUDE_ID))];
            let event = made(&fixture.code, 20_030 + commits, commit, &markers);
            fixture.queue(number, event);
        }
        fixture.said_here(500, Phase::End, &session, &transcript);
        run(&format!("{commits} commits of a session"), &fixture);
        let new = make(30_030);
        for (number, commit) in (1..).zip(&new) {
            fixture.queue_commit(number, 30_030 + commits, commit);
        }
        let pairs: Vec<_> = old.into_iter().zip(new.iter().cloned()).collect();
        let event = replaced(&fixture, 30_030 + commits, Rewrite::Rebase, &pairs);
        fixture.queue(500, event);
        run(&format!("a rebase of {commits} commits"), &fixture);
        for commit in [&new[0], &new[new.len() - 1]] {
            let links = fixture.links(commit);
            assert!(links.contains(&link(session.clone(), "rewritten", &["rewrite:rebase"])));
        }
    }
}

// REQ-NFR-004, REQ-CAPTURE-009
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let fixture = Fixture::with_store("sha1");
    let text = large();
    println!("a transcript of {} bytes", text.len());
    let transcript = fixture.place("p/large.jsonl", text);
    fixture.stop(1, &key(), &transcript);
    run("one large session", &fixture);
    fixture.stop(1, &key(), &transcript);
    run("the same, unchanged", &fixture);

    let fixture = Fixture::with_store("sha1");
    let sessions: Vec<(SessionKey, String)> = (0..1000)
        .map(|number| {
            let id = CLAUDE_ID.replace("0c1d2e3f4a5b", &format!("{number:012}"));
            let transcript =
                fixture.place(&format!("p/{id}.jsonl"), CLAUDE.replace(CLAUDE_ID, &id));
            (claude(&id), transcript)
        })
        .collect();
    println!("1000 transcripts of {} bytes", CLAUDE.len());
    for name in ["1000 small sessions", "the same, unchanged"] {
        for (number, (session, transcript)) in (1..).zip(&sessions) {
            fixture.stop(number, session, transcript);
        }
        run(name, &fixture);
    }
}
