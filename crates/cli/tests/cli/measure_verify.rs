//! The measurements of `verify` and `repair` for REQ-NFR-005. They run only on request, because they take minutes and their
//! results are numbers to read:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli measure_verify -- --nocapture`

use std::time::Instant;

use register_core::record::Record;
use register_kernel::names::LEDGER_REF;
use register_kernel::sha256::hex_digest;

use crate::disturbed::Disturbed;
use crate::make::{entry, link, manifest, session};
use crate::measure::load;
use crate::plant::{git_with, ledger_format, point, session_commit};
use crate::{Fixture, git, run_on};

const LINKS: u64 = 100_000;
/// Links in each commit of the first line. Every tenth commit has a side branch with one more link, which is merged.
const IN_ONE: u64 = 100;
/// Sessions with a transcript here, and those without.
const HERE: u64 = 500;
const AWAY: u64 = 1_500;

/// Writes a history: for each item the records of one commit. Every tenth is a merge with a commit of one link beside it.
fn history(store: &str, base: Option<String>, commits: &[Vec<Record>], loose: bool) {
    let mut stream: Vec<u8> = Vec::new();
    let mut mark = 0u64;
    let mut last = base;
    let mut write = |parents: &[&String], files: &[(&str, &[u8])]| {
        mark += 1;
        let head = format!(
            "commit refs/planted\nmark :{mark}\ncommitter gitregister <gitregister@localhost> {mark} +0000\ndata 8\nrecords\n\n"
        );
        stream.extend(head.bytes());
        for (number, parent) in parents.iter().enumerate() {
            let word = if number == 0 { "from" } else { "merge" };
            stream.extend(format!("{word} {parent}\n").bytes());
        }
        if parents.is_empty() {
            stream.extend(b"deleteall\n");
        }
        for (path, content) in files {
            stream.extend(format!("M 100644 inline {path}\ndata {}\n", content.len()).bytes());
            stream.extend(*content);
            stream.push(b'\n');
        }
        format!(":{mark}")
    };
    for (number, records) in commits.iter().enumerate() {
        let mut files: Vec<(&str, &[u8])> = records
            .iter()
            .map(|one| (one.path(), one.encode()))
            .collect();
        let format = ledger_format();
        if last.is_none() {
            files.push(("format", &format.content));
        }
        last = Some(match &last {
            Some(last) if number % 10 == 9 => {
                let side = write(&[last], &files[..1]);
                let main = write(&[last], &files[1..]);
                write(&[&main, &side], &files[..1])
            }
            last => write(&last.iter().collect::<Vec<_>>(), &files),
        });
    }
    stream.extend(format!("get-mark {}\n", last.unwrap()).bytes());
    let limit = if loose { "1000000" } else { "1" };
    let limit = format!("fastimport.unpackLimit={limit}");
    let args = ["-c", &limit, "fast-import", "--quiet", "--force"];
    let head = git_with(store, &args, &stream);
    git_with(store, &["update-ref", "-d", "refs/planted"], b"");
    point(store, LEDGER_REF, &head);
}

fn time(fixture: &Fixture, arguments: &[&str]) {
    let mut machine = Disturbed::new(&fixture.code);
    let start = Instant::now();
    let ran = run_on(arguments, &mut machine);
    let took = start.elapsed();
    assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
    println!(
        "{}: {:.0} ms, of which {} calls of Git {:.0} ms ({})\n{}",
        arguments.join(" "),
        took.as_secs_f64() * 1000.0,
        machine.git.len(),
        machine.in_git.as_secs_f64() * 1000.0,
        load(),
        ran.out
    );
    // The commands that took longest.
    let mut commands: Vec<_> = machine.took.iter().zip(&machine.git).collect();
    commands.sort();
    for (took, command) in commands.iter().rev().take(6) {
        println!("  {:.0} ms  {command}", took.as_secs_f64() * 1000.0);
    }
}

// REQ-NFR-005
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let mut transcripts = Vec::new();
    let mut records: Vec<Record> = (0..LINKS)
        .map(|number| link(number, number / 50, 0))
        .collect();
    for number in 0..HERE + AWAY {
        let line = format!("{}\n", hex_digest(&number.to_be_bytes()));
        let transcript = line.repeat(1_000);
        let manifest = manifest(&session(number), number, transcript.as_bytes());
        records.push(entry(&manifest));
        if number < HERE {
            transcripts.push((manifest, transcript));
        }
    }
    let commits: Vec<Vec<Record>> = records
        .chunks(IN_ONE as usize)
        .map(<[Record]>::to_vec)
        .collect();
    history(&store, None, &commits, false);
    for (manifest, transcript) in &transcripts {
        session_commit(&store, manifest, transcript.as_bytes());
    }
    git(&store, &["gc", "-q"]);
    let count = |arguments: &[&str]| git(&store, arguments).trim().to_string();
    println!(
        "{} commits, {} of them merges; {HERE} sessions here, {AWAY} not\n{}",
        count(&["rev-list", "--count", LEDGER_REF]),
        count(&["rev-list", "--count", "--merges", LEDGER_REF]),
        count(&["count-objects", "-v"]),
    );
    for _ in 0..3 {
        time(&fixture, &["verify", "--full"]);
    }
    let head = count(&["rev-parse", LEDGER_REF]);
    let new = |from: u64, commits: u64| -> Vec<Vec<Record>> {
        let one = |number| vec![link(number, LINKS, 0)];
        (from..from + commits).map(one).collect()
    };
    history(&store, Some(head.clone()), &new(LINKS, 100), true);
    println!("{}", count(&["count-objects", "-v"]));
    let state = format!("{}/state/verified", fixture.register());
    let noted = std::fs::read(&state).unwrap();
    for _ in 0..5 {
        std::fs::write(&state, &noted).unwrap();
        time(&fixture, &["verify"]);
    }
    for _ in 0..3 {
        time(&fixture, &["verify"]);
    }
    let head = count(&["rev-parse", LEDGER_REF]);
    history(&store, Some(head), &new(2 * LINKS, 1_500), true);
    println!("{}", count(&["count-objects", "-v"]));
    time(&fixture, &["repair"]);
    println!("{}", count(&["count-objects", "-v"]));
    time(&fixture, &["repair"]);
}
