//! Reading and writing a register with 100,000 links (REQ-NFR-005).

use std::path::Path;
use std::time::Duration;

use crate::fixture;
use crate::fixture::ids;
use crate::measure::{Bench, What, Whose, print, time};
use crate::place::{Error, Place, Programs, read, write};
use crate::size::{Kind, key};

const SHOW: Duration = Duration::from_millis(100);
const LINK: Duration = Duration::from_millis(100);
const NEW: Duration = Duration::from_secs(1);
const FULL: Duration = Duration::from_secs(60);

/// How many commits the ledger gets for the measurement of `verify`.
const NEW_COMMITS: usize = 100;

pub fn run(bench: &mut Bench, dir: &Path, programs: &Programs) -> Result<(), Error> {
    let ids = ids(&bench.place)?;
    let foreground = |name, bound| What {
        name,
        bound,
        whose: Whose::Foreground,
    };
    // Another commit each time, all over the history.
    let some = |number: usize| ids[number * 7919 % ids.len()].as_str();

    bench.measure(foreground("show <commit>", Some(SHOW)), |place, number| {
        time(place, place.register_command(&["show", some(number)]))
    })?;
    // A commit of which the first session has its transcript here.
    bench.command(
        "show <commit>, a transcript is here",
        Some(SHOW),
        &["show", &ids[0]],
    )?;
    // The sessions of other commits, so each link is a new one.
    let sessions = ids.len() * 2;
    bench.measure(
        foreground("link <commit> <session>", Some(LINK)),
        |place, number| {
            let session = key((number * 7919 % ids.len() * 2 + sessions / 2) % sessions);
            time(
                place,
                place.register_command(&["link", some(number), &session]),
            )
        },
    )?;

    let near = format!("{}..{}", ids[ids.len() - 11], ids[ids.len() - 1]);
    bench.command("sessions <range of 10>", None, &["sessions", &near])?;
    bench.command("sessions", None, &["sessions"])?;
    bench.command("log -n 10", None, &["log", "-n", "10"])?;
    bench.command("log", None, &["log"])?;
    bench.command("transcript, 1 MiB", None, &["transcript", &key(0)])?;
    bench.command("status", None, &["status"])?;
    bench.command("doctor", None, &["doctor"])?;

    let what = foreground("sync, one new link, the remote is on this disk", None);
    bench.measure(what, |place, number| {
        place
            .quietly()
            .ask(&["link", &ids[0], &format!("perf-agent:sync-{number}")])?;
        time(place, place.register_command(&["sync", "origin"]))
    })?;
    bench.command("resolve <commit>", None, &["resolve", &ids[0]])?;

    verify(bench, &ids)?;
    absent(bench, dir, programs)
    // A command that lands later gets a line here, such as:
    // bench.command("stats", None, &["stats"])?;
}

/// `verify` of what is new and of everything. What it notes about the last good check is put back before each run.
fn verify(bench: &mut Bench, ids: &[String]) -> Result<(), Error> {
    let place = bench.place.clone();
    let noted = place.register("state/verified");
    place.ask(&["verify"])?;
    let before = read(&noted)?;
    for number in 0..NEW_COMMITS {
        place.ask(&[
            "link",
            &ids[number % ids.len()],
            &format!("perf-agent:new-{number}"),
        ])?;
    }
    let what = What {
        name: "verify, 100 new ledger commits",
        bound: Some(NEW),
        whose: Whose::Foreground,
    };
    bench.measure(what, |place, _| {
        write(&noted, &before)?;
        time(place, place.register_command(&["verify"]))
    })?;
    bench.command("verify, nothing new", None, &["verify"])?;
    bench.command("verify --full", Some(FULL), &["verify", "--full"])
}

/// `resolve` and `sessions` in a clone that has none of the linked commits, if that fixture was made.
fn absent(bench: &mut Bench, dir: &Path, programs: &Programs) -> Result<(), Error> {
    let Ok(counts) = fixture::counts(dir, Kind::Absent) else {
        print("resolve, the linked commits are absent: not measured, there is no fixture 'absent'");
        return Ok(());
    };
    let place = Place::new(&dir.join(Kind::Absent.name()), "code", programs);
    let mut other = Bench::new(place, bench.times)?;
    print(&format!("in the fixture 'absent': {counts}"));
    other.command(
        "resolve HEAD, the linked commits are absent",
        None,
        &["resolve", "HEAD"],
    )?;
    other.command(
        "sessions, the linked commits are absent",
        None,
        &["sessions"],
    )?;
    bench.rows.append(&mut other.rows);
    Ok(())
}
