//! Reading and writing a register with 100,000 links (REQ-NFR-005).

use std::path::Path;
use std::time::Duration;

use crate::fixture;
use crate::fixture::ids;
use crate::measure::{Bench, What, Whose, print, time};
use crate::place::{Error, Place, Programs, read, write};
use crate::size::{Kind, key};
use crate::transcript::{Claude, generic};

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
    bench.command("stats", None, &["stats"])?;
    bench.command(
        "export <range of 10>, Agent Trace",
        None,
        &["export", &near, "--format", "agent-trace"],
    )?;
    bench.command(
        "check <range of 10>, linked",
        None,
        &["check", "--policy", "linked", &near],
    )?;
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
    // These measurements change only the disposable copy, after all the runs
    // whose counts must match the reference fixture.
    later_commands(bench, &ids[0])?;
    absent(bench, dir, programs)
}

/// The scan sees an actual agent file. Each purge gets its own new capture.
/// Exclude their preparation from both the clock and the Git process count.
fn later_commands(bench: &mut Bench, first: &str) -> Result<(), Error> {
    let place = bench.place.quietly();
    Claude::new(&place.home(), &place.code, 31, 1024 * 1024)?;
    bench.command(
        "scan, one 1 MiB session, dry run",
        None,
        &["scan", "--since", "all", "--dry-run"],
    )?;
    let file = place.root.join("record.jsonl");
    let what = What {
        name: "purge, one new local session, remote on this disk",
        bound: None,
        whose: Whose::Foreground,
    };
    bench.measure(what, |place, run| {
        let session = format!("remove-{run}");
        write(&file, generic("perf-agent", &session, run as u64 + 1, 4096))?;
        place.quietly().ask(&["import", e2e::text(&file)])?;
        let key = format!("perf-agent:{session}");
        time(place, place.register_command(&["purge", &key]))
    })?;

    // M7-5 item 93. No matching call lets the search stop at the first file.
    let parent = "family";
    write(&file, generic("perf-agent", parent, 11, 4096))?;
    place.ask(&["import", e2e::text(&file)])?;
    place.ask(&["link", first, "perf-agent:family"])?;
    for child in 1..=99 {
        let name = format!("child-{child}");
        let body = generic("perf-agent", &name, child, 4096);
        write(&file, body.replacen('}', r#","parent":"family"}"#, 1))?;
        place.ask(&["import", e2e::text(&file)])?;
    }
    let listed = e2e::Json::parse(&place.ask(&["sessions", "--json"])?)?;
    let family = listed
        .at("sessions")
        .items()
        .iter()
        .find(|entry| entry.at("key").text() == "perf-agent:family");
    if family
        .and_then(|entry| entry.get("started"))
        .map(|n| n.number())
        != Some(99)
    {
        return Err("the measurement needs a session with 99 children".to_string());
    }
    bench.command(
        "why, one linked family with 99 sub-agents",
        None,
        &["why", "part-000/file-00000.txt:1"],
    )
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
