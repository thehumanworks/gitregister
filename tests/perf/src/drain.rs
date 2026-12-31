//! What happens after a hook has returned: the time from its start until the queue is empty (REQ-NFR-004).

use std::time::{Duration, Instant};

use crate::fixture::ids;
use crate::hooks::{call_agent_hook, commit, hook};
use crate::measure::{Bench, Took, What, Whose, memory_of, time, time_with};
use crate::place::{Error, LONGEST, Place, open, output, write};
use crate::transcript::Claude;

const COMMIT: Duration = Duration::from_secs(1);
const CAPTURE: Duration = Duration::from_secs(2);

const MIB: usize = 1024 * 1024;

/// How many commits the rebase has.
const REBASED: usize = 100;

pub fn run(bench: &mut Bench) -> Result<(), Error> {
    let place = bench.place.clone();
    let home = place.home();
    let drain = |name, bound| What {
        name,
        bound,
        whose: Whose::Drain,
    };

    // The number is that of the session.
    for (name, bound, bytes, number, until) in [
        (
            "a commit of an agent, its session has 1 MiB",
            Some(COMMIT),
            MIB,
            11,
            Until::Linked,
        ),
        (
            "a commit of an agent, its session has 30 MiB",
            Some(COMMIT),
            30 * MIB,
            12,
            Until::Linked,
        ),
        (
            "an agent commits and stops, its session has 1 MiB",
            None,
            MIB,
            13,
            Until::Empty,
        ),
    ] {
        commits(bench, drain(name, bound), bytes, number, until)?;
    }
    bench.measure(
        drain("a commit of a person", Some(COMMIT)),
        |place, number| {
            commit(place, "person.txt", &format!("{number}\n"), "By hand")?;
            after(place, Until::Empty, || {
                time(place, hook(place, &["post-commit"], &[]))
            })
        },
    )?;

    for (name, bound, bytes, number) in [
        ("an answer in a session of 1 MiB, captured", None, MIB, 21),
        (
            "an answer in a session of 30 MiB, captured",
            Some(CAPTURE),
            30 * MIB,
            22,
        ),
    ] {
        let mut claude = Claude::new(&home, &place.code, number, bytes)?;
        bench.measure(drain(name, bound), |place, _| {
            claude.turn()?;
            after(place, Until::Empty, || {
                call_agent_hook(place, &claude, "Stop")
            })
        })?;
        end_session(&place, &claude)?;
    }
    let mut claude = Claude::new(&home, &place.code, 23, 30 * MIB)?;
    let what = What {
        name: "import of a transcript of 30 MiB that has grown",
        bound: Some(CAPTURE),
        whose: Whose::Foreground,
    };
    bench.measure(what, |place, _| {
        claude.turn()?;
        time(
            place,
            place.register_command(&["import", e2e::text(&claude.file)]),
        )
    })?;
    // A part of each capture, by itself: the reading of the file and the search for secrets.
    let file = e2e::text(&claude.file).to_string();
    bench.command(
        "redact, a transcript of 30 MiB",
        None,
        &["redact", "--check", &file],
    )?;
    let what = drain("a session of 30 MiB that did not change", None);
    bench.measure(what, |place, _| {
        after(place, Until::Empty, || {
            call_agent_hook(place, &claude, "Stop")
        })
    })?;
    end_session(&place, &claude)?;
    // A commit with an active marker asks for all the stored session heads
    // (View::learn_all). Keep the transcript small so parsing rarely dominates.
    commits(
        bench,
        drain("a marked commit, 4 KiB session, learn_all", None),
        4096,
        24,
        Until::Empty,
    )?;
    rebase(bench)
}

/// The commits of a session. The hook of a commit names it, so the link is there after the first drain. The event of the
/// commit stays until the agent has stopped and its transcript was read again, because that can say more.
fn commits(
    bench: &mut Bench,
    what: What<'_>,
    bytes: usize,
    number: u64,
    until: Until,
) -> Result<(), Error> {
    let place = bench.place.clone();
    let mut claude = Claude::new(&place.home(), &place.code, number, bytes)?;
    // The event of a start waits for the next hook that starts a drain.
    call_agent_hook(&place, &claude, "SessionStart")?;
    let stop = |place: &Place, claude: &Claude| {
        after(place, Until::Empty, || {
            call_agent_hook(place, claude, "Stop")
        })
    };
    stop(&place, &claude)?;
    let path = format!("agent-{number}.txt");
    let mut last = String::new();
    bench.measure(what, |place, run| {
        let content = format!("The change of run {run}.\n");
        claude.edit(&place.code.join(&path), &content)?;
        let call = claude.begin_shell("git commit -m 'By the agent'")?;
        let (id, printed) = commit(place, &path, &content, "By the agent")?;
        // A drain waits for a transcript that goes on in a later second than the commit. A person waits for that second as
        // well, but here it would be the most of the time.
        claude.later = 2_000;
        claude.end(&call, &printed)?;
        claude.later = 0;
        last = id;
        let took = after(place, until, || {
            let took = time(place, hook(place, &["post-commit"], &claude.markers()))?;
            match until {
                Until::Linked => Ok(took),
                Until::Empty => call_agent_hook(place, &claude, "Stop"),
            }
        })?;
        if until == Until::Linked {
            stop(&place.quietly(), &claude)?;
        }
        Ok(took)
    })?;
    end_session(&place, &claude)?;
    // The queue can also become empty because everything failed.
    let shown = place.ask(&["show", &last])?;
    if !shown.contains(&claude.id) {
        return Err(format!(
            "{}: the commit has no link to its session:\n{shown}",
            what.name
        ));
    }
    Ok(())
}

/// Stop ends a turn. Until the session ends, even a commit marked by another agent
/// in this worktree waits for this transcript to reach past the commit (§5.2).
fn end_session(place: &Place, claude: &Claude) -> Result<(), Error> {
    after(place, Until::Empty, || {
        call_agent_hook(place, claude, "SessionEnd")
    })?;
    Ok(())
}

/// A rebase of commits that have ten sessions each.
fn rebase(bench: &mut Bench) -> Result<(), Error> {
    let old = ids(&bench.place)?;
    let old = &old[..REBASED.min(old.len())];
    let what = What {
        name: "a rebase of 100 commits with 10 links each",
        bound: None,
        whose: Whose::Drain,
    };
    let mut last = String::new();
    bench.measure(what, |place, number| {
        let new = replacements(place, old.len(), number)?;
        let pairs = old
            .iter()
            .zip(&new)
            .map(|(old, new)| format!("{old} {new}\n"));
        let input = place.root.join("pairs");
        write(&input, pairs.collect::<String>())?;
        last = new[0].clone();
        after(place, Until::Empty, || {
            time_with(place, hook(place, &["post-rewrite", "rebase"], &[]), &input)
        })
    })?;
    let shown = bench.place.ask(&["show", &last])?;
    match shown.contains(crate::size::AGENT) {
        true => Ok(()),
        false => Err(format!("{}: a new commit has no link:\n{shown}", what.name)),
    }
}

/// Makes as many new commits on a branch of their own, the oldest first.
fn replacements(place: &Place, count: usize, run: usize) -> Result<Vec<String>, Error> {
    let branch = format!("refs/heads/rebased-{run}");
    let mut stream = String::new();
    for number in 0..count {
        let message = format!("Rebased {run} {number}");
        stream += &format!("commit {branch}\n");
        let date = 1_790_000_000 + run * count + number;
        stream += &format!("committer Ada Example <ada@example.com> {date} +0000\n");
        stream += &format!("data {}\n{message}\n", message.len());
        stream += &format!(
            "M 100644 inline rebased.txt\ndata {}\n{message}\n",
            message.len()
        );
    }
    let file = place.root.join("replacements");
    write(&file, stream)?;
    let mut command = place.command("git", &["fast-import", "--quiet"]);
    command.stdin(open(&file)?);
    output(command)?;
    let listed = place.git(&["rev-list", "--reverse", &branch])?;
    Ok(listed.lines().map(String::from).collect())
}

/// What a drain is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Until {
    /// The ledger has a new commit.
    Linked,
    /// No event is left.
    Empty,
}

/// Calls a hook and waits until what it asked for was done. The time is from the start of the hook to that moment. Then it
/// waits for the end of the drain, which can still pack the store.
fn after(
    place: &Place,
    until: Until,
    hook: impl FnOnce() -> Result<Took, Error>,
) -> Result<Took, Error> {
    // A ref that a drain has moved is a file of its own.
    let ledger = place.register("store.git/refs/register/ledger");
    let head = || std::fs::read(&ledger).ok();
    let before = head();
    let is_done = || match until {
        Until::Linked => head().is_some_and(|now| Some(now) != before),
        Until::Empty => place.events() == 0,
    };
    let start = Instant::now();
    hook()?;
    let (mut memory, mut process) = (None, None);
    while !is_done() {
        if start.elapsed() > LONGEST {
            let status = place.ask(&["status"])?;
            return Err(format!("the drain does not do its work:\n{status}"));
        }
        // The listing of the processes takes a while, so only a run that is not measured asks for it.
        if place.counting.is_some() {
            process = process.or(place.drains()?.first().copied());
            memory = process.and_then(memory_of).max(memory);
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    let time = start.elapsed();
    place.settle()?;
    match failures(place) {
        0 => Ok(Took { time, memory }),
        count => Err(format!(
            "{count} events failed; see {}",
            place.register("log").display()
        )),
    }
}

/// How many events were set aside.
fn failures(place: &Place) -> usize {
    let listed = std::fs::read_dir(place.register("events/failed"));
    listed.map_or(0, Iterator::count)
}
