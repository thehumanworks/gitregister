//! What a hook does when Git never answers for a directory: it has one time for all of them, and waits for none.

use std::fs;
use std::time::{Duration, Instant};

use register_host::{HookPlace, Host, HostError};

use crate::running::{signal, wait_until_gone};
use crate::support::{TempDir, make_repository};
use crate::{fake_git, host_with, real_git};

/// A time that is over at once, for programs that do not end in any.
const SHORT: Duration = Duration::from_millis(300);

/// Far longer than what is waited for takes on any machine, and shorter than the programs here go on.
const LONG: Duration = Duration::from_secs(60);

/// A `git` that does `stuck` for a directory with `slow` in its path, and passes on every other call. Gives the `PATH`.
fn stalling_git(dir: &TempDir, stuck: &str) -> String {
    let real = real_git();
    let path = std::env::var("PATH").unwrap();
    // The arguments are looked at too: the real Git goes to the directory itself.
    let body =
        format!("case \"$* $(pwd -P)\" in */slow*) {stuck};; *) exec '{real}' \"$@\";; esac");
    format!("{}:{path}", fake_git(dir, &body))
}

/// The words that a script wrote, once it has written so many.
fn numbers(path: &str) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.split_whitespace().map(str::to_string).collect()
}

fn is_late(place: &Result<HookPlace, HostError>) -> bool {
    matches!(place, Err(HostError::Io { kind, .. }) if *kind == std::io::ErrorKind::TimedOut)
}

// REQ-CAPTURE-008, REQ-NFR-004 (DECISIONS D100 point 7): wherever the slow ones stand and however many they are, the others
// get their answers, in the order in which they were asked for, and the host is where it was after one look after the other.
#[test]
fn a_directory_that_never_answers_takes_nothing_from_the_others() {
    let dir = TempDir::new();
    let [one, two, slow, more, plain] =
        ["one", "two", "slow", "slow too", "plain"].map(|name| dir.at(name));
    make_repository(&one, "sha1");
    make_repository(&two, "sha256");
    for place in [&slow, &more, &plain] {
        fs::create_dir(place).unwrap();
    }
    let started = dir.at("started");
    let path = stalling_git(&dir, &format!("echo $$ >> '{started}'; exec sleep 300"));
    let [a, b, s, t, p] = [&one, &two, &slow, &more, &plain].map(String::as_str);
    for places in [
        &[a, s, b][..],
        &[s, a, t, p, b, s],
        &[b, s, s, s, s, s, s, a],
        &[t, s],
    ] {
        fs::write(&started, "").unwrap();
        let mut host = host_with("/", &[("PATH", &path)]);
        let start = Instant::now();
        let found = host.discover_each_for_hook(places);
        assert!(start.elapsed() < LONG);
        assert_eq!(found.len(), places.len());
        for (place, found) in places.iter().zip(&found) {
            match *place {
                it if it == s || it == t => assert!(is_late(found), "{found:?}"),
                it if it == p => assert!(matches!(found, Err(HostError::GitFailed { .. }))),
                it => {
                    let layout = &found.as_ref().unwrap().layout;
                    assert_eq!(layout.worktree.as_deref(), Some(it), "{places:?}");
                }
            }
        }
        // It works in the last directory, on the last repository that it found.
        let here = format!("{}/x", places.last().unwrap());
        assert_eq!(host.absolute("x"), Ok(here));
        if let Some(Ok(last)) = found.iter().rfind(|found| found.is_ok()) {
            assert_eq!(host.discover().as_ref(), Ok(&last.layout));
        }
        for (place, found) in places.iter().zip(&found) {
            assert_eq!(host.return_to(place), found.is_ok(), "{places:?}");
        }
        // Its own children, so nothing is left of them, not even a status that nobody took.
        let numbers = numbers(&started);
        assert_eq!(numbers.len(), found.iter().filter(|it| is_late(it)).count());
        for number in numbers {
            assert!(!signal("0", &number), "{number} is there");
        }
    }
    let mut host = host_with("/", &[("PATH", &path)]);
    assert_eq!(host.discover_each_for_hook(&[]), []);
    let mut without = host_with("/", &[("PATH", "")]);
    let none = Err(HostError::GitNotFound);
    assert_eq!(
        without.discover_each_for_hook(&[a, b]),
        [none.clone(), none]
    );
}

// REQ-CAPTURE-008, REQ-NFR-004: a program that ignores the polite signal, and one that holds its output through a child of its
// own, whether it goes on itself or not.
#[test]
fn a_git_that_does_not_end_is_ended_with_its_children() {
    let dir = TempDir::new();
    let slow = dir.at("slow");
    make_repository(&slow, "sha1");
    let started = dir.at("started");
    let real = real_git();
    let child = format!("sleep 300 3>&- & echo \"$$ $!\" >> '{started}'");
    let look = |stuck: &str, time: Duration| {
        fs::write(&started, "").unwrap();
        let path = stalling_git(&dir, stuck);
        let mut host = host_with("/", &[("PATH", &path)]).with_time_to_look(time);
        let start = Instant::now();
        let place = host.discover_for_hook(Some(&slow), false);
        assert!(start.elapsed() < LONG, "{stuck}");
        (place, numbers(&started))
    };
    for stuck in [
        format!("trap '' TERM INT HUP; {child}; wait; sleep 300"),
        // It has said all that it was asked, and does not end.
        format!("trap '' TERM; {child}; '{real}' \"$@\"; wait"),
        // The same after it closed its output.
        format!(
            "trap '' TERM; exec 3>&1 >/dev/null; {child}; '{real}' \"$@\" >&3; exec 3>&-; wait"
        ),
    ] {
        let (place, numbers) = look(&stuck, SHORT);
        assert!(is_late(&place), "{stuck}: {place:?}");
        // The shell may have been ended before it came to say it.
        if let [own, of_child] = &numbers[..] {
            assert!(!signal("0", own), "{stuck}");
            wait_until_gone("the child", "0", &[of_child, &format!("-{own}")]);
        }
    }

    // One that has ended has answered, whoever holds its output. Nobody waits for that one, and it is none of ours.
    let (place, numbers) = look(&format!("{child}; '{real}' \"$@\"; exit $?"), LONG * 2);
    let of_child = numbers.last().unwrap();
    assert!(signal("KILL", of_child));
    assert_eq!(place.unwrap().layout.worktree, Some(slow.clone()));

    // One that says more than anybody asked for has not the whole time for it.
    let (place, _) = look("exec yes", LONG * 2);
    assert!(
        matches!(place, Err(HostError::OutputTooLarge { .. })),
        "{place:?}"
    );
}

// REQ-CAPTURE-008: whoever starts a program in a directory waits until it is there, and on a network that is gone this never
// ends, for no signal and no limit. So Git starts elsewhere and goes there itself.
#[test]
fn no_program_is_started_in_a_directory_that_is_looked_at() {
    let dir = TempDir::new();
    let code = dir.at("code");
    make_repository(&code, "sha1");
    let said = dir.at("said");
    let body = format!("pwd -P >> '{said}'; exec '{}' \"$@\"", real_git());
    let path = fake_git(&dir, &body);
    let mut named = host_with("/", &[("PATH", &path)]);
    let mut own = host_with(&code, &[("PATH", &path)]);
    for place in [
        named.discover_for_hook(Some(&code), false),
        named.discover_each_for_hook(&[&code]).remove(0),
        own.discover_for_hook(None, true),
    ] {
        assert_eq!(place.unwrap().layout.worktree.as_ref(), Some(&code));
    }
    assert_eq!(fs::read_to_string(said).unwrap(), "/\n/\n/\n");
}
