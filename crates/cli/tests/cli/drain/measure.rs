//! The measurement of a drain (REQ-NFR-004). It runs only on request, because its result is numbers to read:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli drain::measure -- --nocapture`

use std::time::Instant;

use register_cli::drain::{Packing, drain};
use register_core::ids::SessionKey;

use super::CLAUDE;
use super::{CLAUDE_ID, claude};
use crate::Fixture;
use crate::disturbed::Disturbed;
use crate::import::key;
use crate::measure::large;

fn run(name: &str, fixture: &Fixture) {
    let layout = fixture.layout();
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let start = Instant::now();
    let done = drain(&mut &mut machine, &layout, Packing::Auto);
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

// REQ-NFR-004, REQ-CAPTURE-009
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let fixture = Fixture::with_store("sha1");
    let text = large();
    println!("a transcript of {} bytes", text.len());
    let transcript = fixture.place("large.jsonl", text);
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
