//! A writer that is really killed, at any moment and also in the middle of what Git does (REQ-STORE-007).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use register_core::plan::Moves;
use register_core::record::Record;
use register_host::{Applied, Limits, Locked, RealHost, Store};
use register_kernel::redact::Redacted;

use crate::apply::{check_history, leftovers};
use crate::make::{adding, entry, link, redacted, session, snapshot};
use crate::{Fixture, host, session_head};

const PLACE: &str = "GITREGISTER_TEST_PLACE";
const ROUND: &str = "GITREGISTER_TEST_ROUND";

fn text(round: u64) -> Redacted {
    redacted(&format!("text of round {round}\n"))
}

/// What each round adds. Its session is replaced in every round.
fn records(round: u64) -> Vec<Record> {
    let manifest = snapshot(&session(1), round, &text(round)).manifest;
    vec![entry(&manifest), link(round, 1, 0), link(round, 2, 0)]
}

/// Reads the store, plans the round and applies the plan.
fn write(host: &mut RealHost, round: u64) -> Applied {
    let layout = host.discover().unwrap();
    let (of, text) = (session(1), text(round));
    let old = session_head(host, &layout, &of);
    let mut store = Store::new(host, &layout, Limits::default());
    let mut plan = adding(store.ledger_head().unwrap(), records(round));
    let new = vec![snapshot(&of, round, &text)];
    plan.replace_session(&of, old, new).unwrap();
    store.apply(&plan, Locked::Held).unwrap()
}

/// Not a test of its own: the body of the process that is killed. Without a place it does nothing.
#[test]
fn child() {
    let Ok(place) = std::env::var(PLACE) else {
        return;
    };
    let round = std::env::var(ROUND).unwrap().parse().unwrap();
    println!("ready");
    std::io::stdout().flush().unwrap();
    write(&mut host(&place), round);
    sleep(Duration::from_secs(60));
}

fn start(place: &str, round: u64) -> Child {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "killed::child", "--nocapture"])
        .env(PLACE, place)
        .env(ROUND, round.to_string())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("ready")));
    child
}

/// How long this machine needs for a write now. The kills are steered from there.
fn measured() -> Duration {
    let mut fixture = Fixture::new("sha1");
    let start = Instant::now();
    write(&mut fixture.host, 1);
    start.elapsed()
}

/// True when a killed Git left work half done: a pack that `fast-import` had not finished, or temporary refs, which are
/// there from its end until the transaction. Only names are read, so a file that vanishes meanwhile does no harm.
fn is_half_done(fixture: &Fixture) -> bool {
    let packs = format!("{}/objects/pack", fixture.layout.store());
    let names = std::fs::read_dir(packs).unwrap();
    let mut names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.any(|name| name.starts_with("tmp_") || name.ends_with(".keep"))
        || fixture.refs().contains("refs/register/tmp/")
}

/// Ends the child at once, like `kill -9`, and with it the Git that it started, or not.
fn kill(mut child: Child, with_git: bool) {
    if with_git {
        let kill = format!("kill -s KILL -- -{}", child.id());
        let done = Command::new("/bin/sh").args(["-c", &kill]).status();
        assert!(done.unwrap().success());
    } else {
        child.kill().unwrap();
    }
    child.wait().unwrap();
}

// REQ-STORE-007, REQ-LEDGER-001
#[test]
fn a_writer_that_is_killed_loses_nothing_and_the_next_one_tidies_up() {
    const ROUNDS: u64 = 40;
    let mut fixture = Fixture::new("sha1");
    let mut seen = [0, 0];
    let mut half_done = 0;
    // The moment of the write as the kills so far show it: each one that came before it moves it up, and each one
    // that came after it moves it down. No fixed time would do, because the load of the machine decides.
    let mut moment = measured();
    for round in 1..=ROUNDS {
        // The last rounds leave Git alive, which then goes on beside the next writer.
        let with_git = round <= ROUNDS * 3 / 4;
        let child = start(&fixture.code, round);
        // From the start of the write to well after it, in steps that alternate between early and late.
        let delay = moment * (round * 37 % 150) as u32 / 100;
        sleep(delay);
        kill(child, with_git);
        half_done += u32::from(with_git && is_half_done(&fixture));
        let is_written = fixture.head().is_some_and(|head| {
            let ledger = fixture.store().read_ledger(&head).unwrap();
            ledger.get(link(round, 1, 0).path()).is_some()
        });
        seen[usize::from(is_written)] += 1;
        moment = if is_written {
            moment.min(delay)
        } else {
            moment.max(delay)
        };

        while write(&mut fixture.host, round) == Applied::Moved {}
        if with_git {
            assert_eq!(leftovers(&fixture), [""; 0], "round {round}");
        }
    }
    eprintln!(
        "kills: {seen:?} before and after the write, {half_done} in the middle of Git's work"
    );
    assert!(!seen.contains(&0), "killed too early or too late: {seen:?}");

    let start = Instant::now();
    while !leftovers(&fixture).is_empty() {
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(
            write(&mut fixture.host, ROUNDS),
            Applied::Done(Moves::default())
        );
    }
    let head = fixture.head().unwrap();
    let ledger = fixture.store().read_ledger(&head).unwrap();
    assert_eq!(ledger.len() as u64, 3 * ROUNDS);
    for record in (1..=ROUNDS).flat_map(records) {
        assert!(ledger.get(record.path()).is_some());
    }
    assert_eq!(check_history(&mut fixture, &head) as u64, ROUNDS);
    fixture.git(&["fsck", "--strict"]);
}
