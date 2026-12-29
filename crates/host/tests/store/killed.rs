//! A writer that is really killed, at known points of its write and at any moment, alone or with the Git that it
//! started (REQ-STORE-007).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use register_core::hashed::Hashed;
use register_core::plan::Moves;
use register_core::record::Record;
use register_host::{Host, Layout, Limits, Locked, RealHost, Store};

use crate::apply::{check_history, leftovers};
use crate::make::{adding, entry, link, redacted, session, snapshot};
use crate::running::{Running, signal, wait_until_gone};
use crate::support::put_program;
use crate::{Fixture, PATIENCE, hold, host, moves, session_head, wait_until};

const PLACE: &str = "GITREGISTER_TEST_PLACE";
const ROUND: &str = "GITREGISTER_TEST_ROUND";

fn text(round: u64) -> Hashed {
    redacted(&format!("text of round {round}\n"))
}

/// What each round adds. Its session is replaced in every round.
fn records(round: u64) -> Vec<Record> {
    let manifest = snapshot(&session(1), round, &text(round)).manifest;
    vec![entry(&manifest), link(round, 1, 0), link(round, 2, 0)]
}

/// Takes the lock, reads the store, plans the round and applies the plan. Nobody can come between.
fn write(host: &mut RealHost, round: u64) -> Moves {
    let layout = host.discover().unwrap();
    let lock = hold(host, &layout);
    write_with(host, &layout, lock, round)
}

/// The same after a writer that was killed. As long as a process of its group is alive, that one may have the lock, and
/// it takes the time that it needs on this machine.
fn write_after(killed: u32, host: &mut RealHost, round: u64) {
    let layout = host.discover().unwrap();
    let path = layout.lock();
    let mut since = Instant::now();
    while host.try_lock(&path).unwrap() != Locked::Held {
        if signal("0", &format!("-{killed}")) {
            since = Instant::now();
        }
        assert!(since.elapsed() < PATIENCE, "nobody can have the lock");
        sleep(Duration::from_millis(5));
    }
    write_with(host, &layout, Locked::Held, round);
}

fn write_with(host: &mut RealHost, layout: &Layout, lock: Locked, round: u64) -> Moves {
    let (of, text) = (session(1), text(round));
    let old = session_head(host, layout, &of);
    let mut store = Store::new(host, layout, Limits::default());
    let mut plan = adding(store.ledger_head().unwrap(), records(round));
    let new = vec![snapshot(&of, round, &text)];
    plan.replace_session(&of, old, new).unwrap();
    let applied = store.apply(&plan, lock);
    host.unlock(&layout.lock()).unwrap();
    moves(applied)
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
    sleep(Duration::from_secs(600));
}

/// Starts a writer in a second process. With a stand-in, that is the Git which it finds.
fn start(place: &str, round: u64, stand_in: Option<&StandIn>) -> Running {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.envs([crate::support::ceiling()]);
    command
        .args(["--exact", "killed::child", "--nocapture"])
        .env(PLACE, place)
        .env(ROUND, round.to_string())
        .stdout(Stdio::piped());
    if let Some(stand_in) = stand_in {
        let path = std::env::var("PATH").unwrap();
        command.env("PATH", format!("{}/bin:{path}", stand_in.at));
    }
    let mut child = Running::start(&mut command);
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("ready")));
    child
}

/// Ends the child at once, like `kill -9`, and then the Git that it started, or not. Gives the group of both. The child
/// goes first, while that Git still waits: a signal needs its time, and a child that heard of the end of its Git before its
/// own would start another one.
fn kill(mut child: Running, with_git: bool) -> u32 {
    let group = child.id();
    child.kill().unwrap();
    child.wait().unwrap();
    if with_git {
        // A signal can miss a process that is just being started. That one would keep the lock.
        wait_until_gone("the group ends", "KILL", &[format!("-{group}")]);
    }
    group
}

/// Where in a write the Git stops and waits.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Before,
    /// With what the real Git has open and locked in the middle of its work.
    Within,
    After,
}

/// A `git` that stops at one command until it is told to go on, or its directory is gone. All others are the real one. When
/// the test is killed, nobody tells it and the directory stays, so after two minutes or more it fails.
struct StandIn {
    at: String,
}

impl StandIn {
    fn new(at: String, word: &str, when: When) -> StandIn {
        let path = std::env::var_os("PATH").unwrap();
        let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
        let git = git.into_iter().find(|git| git.is_file()).unwrap();
        let git = git.to_str().unwrap();
        let stop = match (when, word) {
            (When::Before, _) => format!("hold; exec '{git}' \"$@\""),
            (When::After, _) => format!("'{git}' \"$@\"; status=$?; hold; exit $status"),
            // Half of the objects are in an unfinished pack.
            (When::Within, "fast-import") => format!(
                "cat > '{at}/in'; half=$(($(wc -c < '{at}/in') / 2))
                {{ head -c $half '{at}/in'; hold; }} | '{git}' \"$@\""
            ),
            // Every ref is locked, and none has moved.
            (When::Within, _) => {
                format!("{{ sed 's/^commit$/prepare/'; hold; }} | '{git}' \"$@\"")
            }
        };
        let command = if word == "fast-import" {
            word
        } else {
            "update-ref"
        };
        let script = format!(
            "#!/bin/sh
            hold() {{
                echo > '{at}/waits'; n=0
                while [ -d '{at}' ] && [ ! -e '{at}/go' ]; do n=$((n + 1)); [ $n -gt 12000 ] && exit 99; sleep 0.01; done
            }}
            for arg; do [ \"$arg\" = {command} ] && stop=yes; done
            [ -z \"$stop\" ] && exec '{git}' \"$@\"
            if [ {word} = ledger ] && [ ! -e '{at}/first' ]; then
                echo > '{at}/first'
                exec '{git}' \"$@\"
            fi
            {stop}
            "
        );
        put_program(format!("{at}/bin/git"), script, 0o755);
        StandIn { at }
    }

    fn is_waiting(&self) -> bool {
        fs::exists(format!("{}/waits", self.at)).unwrap()
    }

    fn go_on(&self) {
        fs::write(format!("{}/go", self.at), "").unwrap();
    }
}

/// Whether a round is in the ledger.
fn is_written(fixture: &mut Fixture, round: u64) -> bool {
    fixture.head().is_some_and(|head| {
        let ledger = fixture.store().read_ledger(&head).unwrap();
        ledger.get(link(round, 1, 0).path()).is_some()
    })
}

/// Checks that the rounds are all there, each once.
fn check_rounds(fixture: &mut Fixture, rounds: u64) {
    let head = fixture.head().unwrap();
    let ledger = fixture.store().read_ledger(&head).unwrap();
    assert_eq!(ledger.len() as u64, 3 * rounds);
    for record in (1..=rounds).flat_map(records) {
        assert!(ledger.get(record.path()).is_some());
    }
    assert_eq!(check_history(fixture, &head) as u64, rounds);
    fixture.git(&["fsck", "--strict"]);
}

// REQ-STORE-007, REQ-LEDGER-001, DECISIONS D31: killed at known points. While a Git that lost its writer is at work,
// nobody gets the lock, and whoever gets it afterwards finds the store at rest.
#[test]
fn a_git_that_lost_its_writer_keeps_the_lock_until_it_ends() {
    let mut fixture = Fixture::new("sha1");
    let mut round = 0;
    for word in ["fast-import", "sessions", "ledger"] {
        for when in [When::Before, When::Within, When::After] {
            for with_git in [true, false] {
                round += 1;
                let name = format!("{word} {when:?}, killed with Git: {with_git}");
                let at = fixture.dir.at(&format!("stand-in-{round}"));
                let stand_in = StandIn::new(at, word, when);
                let writer = start(&fixture.code, round, Some(&stand_in));
                wait_until(&name, || stand_in.is_waiting());
                let store = fixture.layout.store();
                match (when, word) {
                    (When::Within, "fast-import") => wait_until("a pack", || {
                        let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
                        let mut names = names.map(|entry| entry.unwrap().file_name());
                        names.any(|name| name.to_str().unwrap().starts_with("tmp_pack_"))
                    }),
                    (When::Within, _) => wait_until("locks", || {
                        // The first one checks the ledger but deletes no temporary refs yet.
                        let of =
                            register_kernel::names::session_ref(session(1).id().as_str()).unwrap();
                        let other = if word == "sessions" {
                            of.as_str()
                        } else {
                            "packed-refs"
                        };
                        let names = ["refs/register/ledger", other];
                        let is_locked = |name| fs::exists(format!("{store}/{name}.lock"));
                        names.into_iter().all(|name| is_locked(name).unwrap())
                    }),
                    _ => {}
                }
                let killed = kill(writer, with_git);
                if with_git {
                    let is_done = (word, when) == ("ledger", When::After);
                    assert_eq!(is_written(&mut fixture, round), is_done, "{name}");
                    let is_clean = is_done || (word, when) == ("fast-import", When::Before);
                    assert_eq!(leftovers(&fixture).is_empty(), is_clean, "{name}");
                } else {
                    let lock = fixture.layout.lock();
                    for _ in 0..3 {
                        assert_eq!(fixture.host.try_lock(&lock), Ok(Locked::Busy), "{name}");
                    }
                    stand_in.go_on();
                }
                // It waits for the lock, and nothing else has to be waited for.
                write_after(killed, &mut fixture.host, round);
                assert!(is_written(&mut fixture, round));
                assert_eq!(leftovers(&fixture), [""; 0], "{name}");
                assert_eq!(fs::read(fixture.layout.lock()).unwrap(), b"", "{name}");
            }
        }
    }
    check_rounds(&mut fixture, round);
}

/// How long this machine needs for a write now. The kills are steered from there.
fn measured() -> Duration {
    let mut fixture = Fixture::new("sha1");
    let start = Instant::now();
    write(&mut fixture.host, 1);
    start.elapsed()
}

// REQ-STORE-007, REQ-LEDGER-001: killed at moments that nobody chose. The test above has the points that have to be
// seen; which ones are seen here depends on the machine.
#[test]
fn a_writer_that_is_killed_loses_nothing_and_the_next_one_tidies_up() {
    const ROUNDS: u64 = 24;
    let mut fixture = Fixture::new("sha1");
    let mut seen = [0, 0];
    let mut half_done = 0;
    // The moment of the write as the kills so far show it: each one that came before it moves it up, and each one
    // that came after it moves it down. No fixed time would do, because the load of the machine decides.
    let mut moment = measured();
    for round in 1..=ROUNDS {
        // Every third round leaves Git alive.
        let with_git = round % 3 != 0;
        let child = start(&fixture.code, round, None);
        // From the start of the write to well after it, in steps that alternate between early and late.
        let delay = moment * (round * 37 % 150) as u32 / 100;
        sleep(delay);
        let killed = kill(child, with_git);
        if with_git {
            half_done += u32::from(!leftovers(&fixture).is_empty());
            let is_written = is_written(&mut fixture, round);
            seen[usize::from(is_written)] += 1;
            moment = if is_written {
                moment.min(delay)
            } else {
                moment.max(delay)
            };
        }
        write_after(killed, &mut fixture.host, round);
        assert_eq!(leftovers(&fixture), [""; 0], "round {round}");
    }
    eprintln!(
        "kills: {seen:?} before and after the write, {half_done} in the middle of Git's work"
    );
    check_rounds(&mut fixture, ROUNDS);
}
