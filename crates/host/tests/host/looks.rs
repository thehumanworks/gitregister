//! What a host does with paths that somebody else wrote, when the place where one leads never answers. The program that looks
//! is another process, for which a script stands here: no test can make a file system that never answers.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use register_host::{Host, Locked, Look, Mode, RealHost};

use crate::running::{signal, wait_until_gone};
use crate::support::{TempDir, plain_env, put_program};
use crate::take;

/// Long enough for an answer of a script on a machine that does much else.
const TIME: Duration = Duration::from_secs(2);

/// Far longer than what is waited for takes on any machine, and shorter than the scripts here go on.
const LONG: Duration = Duration::from_secs(60);

/// The program that looks: `path` is asked about, and `case` is what it does for some paths. For any other it says that
/// something is there. It notes its number in `started` and each path in `asked`.
fn script(dir: &TempDir, cases: &str) -> RealHost {
    let program = dir.at("looker");
    let [started, asked] = ["started", "asked"].map(|name| dir.at(name));
    let body = format!(
        "#!/bin/sh\necho $$ >> '{started}'\n[ \"$*\" = look-at-paths ] || exit 9\necho 'gitregister looks 1'\nwhile IFS= read -r path; do echo \"$path\" >> '{asked}'; case $path in {cases} *) echo \"@$path\";; esac; done\n"
    );
    put_program(&program, body, 0o755);
    let env = plain_env(Path::new("/dev/null"));
    RealHost::new("/".into(), env, program.into(), Mode::Background).with_time_to_look(TIME)
}

/// What the scripts do for a path in a place that is gone.
const DEAD: &str = "*/dead*) exec sleep 300;;";

fn lines(dir: &TempDir, name: &str) -> Vec<String> {
    let text = fs::read_to_string(dir.at(name)).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

fn at(path: &str) -> Look {
    Look::At(path.to_string())
}

/// Looks at the paths. Those with `dead` in them do not answer and every other one does.
fn looks_past_the_dead(host: &mut RealHost, paths: &[&str]) {
    let expected = paths.iter().map(|path| match path.contains("/dead") {
        true => Look::Silent,
        false => at(path),
    });
    let expected: Vec<Look> = expected.collect();
    assert_eq!(host.look_each(paths), expected, "{paths:?}");
}

// REQ-CAPTURE-008, REQ-NFR-004: wherever the path stands that does not answer, the others get their answers, and nothing below
// it is asked about again.
#[test]
fn a_path_that_never_answers_takes_nothing_from_the_others() {
    for paths in [
        &["/dead", "/a", "/b"][..],
        &["/a", "/dead", "/b"],
        &["/a", "/b", "/dead"],
        &["/a", "/dead", "/dead", "/dead/x/y", "/b", "/dead/z"],
    ] {
        let dir = TempDir::new();
        let mut host = script(&dir, DEAD);
        let start = Instant::now();
        looks_past_the_dead(&mut host, paths);
        // Another call of the same command.
        looks_past_the_dead(&mut host, &["/dead/more", "/c", "/dead"]);
        assert!(start.elapsed() < LONG);
        let asked = lines(&dir, "asked");
        let of_dead = asked.iter().filter(|path| path.starts_with("/dead"));
        assert_eq!(of_dead.collect::<Vec<_>>(), ["/dead"], "{paths:?}");
        drop(host);
        wait_until_gone("the programs", "0", &lines(&dir, "started"));
    }
}

// REQ-CAPTURE-008: many files in one place that is gone. When two in a directory did not answer and none has, no third one is
// waited for. A directory in which something answers is not given up: the others in it can be on this machine.
#[test]
fn a_directory_that_never_answers_is_given_up() {
    let dir = TempDir::new();
    let mut host = script(&dir, DEAD);
    let many: Vec<String> = (0..1_000).map(|one| format!("/net/dead{one}/x")).collect();
    let mut paths = vec!["/net/x"];
    paths.extend(many.iter().map(String::as_str));
    paths.push("/other");
    // `/net` answers for a name, so its other names are asked about for as long as there is time.
    let looks = host.look_each(&paths);
    assert_eq!(looks[0], at("/net/x"));
    assert!(looks[1..=1_000].iter().all(|look| *look == Look::Silent));
    let asked = lines(&dir, "asked").len();
    assert!((3..100).contains(&asked), "{asked}");

    let dir = TempDir::new();
    let mut host = script(&dir, "/net/*) exec sleep 300;;");
    let many: Vec<String> = (0..1_000).map(|one| format!("/net/{one}")).collect();
    let mut paths: Vec<&str> = many.iter().map(String::as_str).collect();
    paths.push("/other");
    let looks = host.look_each(&paths);
    assert!(looks[..1_000].iter().all(|look| *look == Look::Silent));
    // There was time left for what is elsewhere.
    assert_eq!(looks[1_000], at("/other"));
    assert_eq!(
        host.look_each(&["/net", "/netx"])[..],
        [Look::Silent, at("/netx")]
    );
}

// REQ-CAPTURE-008: the time is that of the whole command and not of a path or a call.
#[test]
fn a_command_waits_only_so_long_for_all_paths() {
    let dir = TempDir::new();
    let mut host = script(&dir, DEAD);
    let short = Duration::from_millis(400);
    host = host.with_time_to_look(short);
    let start = Instant::now();
    for one in 0..200 {
        let path = format!("/net{one}/dead");
        assert_eq!(host.look_each(&[&path]), [Look::Silent]);
    }
    // Twice the time, and what the programs need to start. Each path alone would take longer than that.
    assert!(start.elapsed() < short * 40, "{:?}", start.elapsed());
    // Then nothing is asked at all, whatever it is.
    let started = lines(&dir, "started").len();
    assert_eq!(host.look_each(&["/a"]), [Look::Silent]);
    assert_eq!(lines(&dir, "started").len(), started);
}

// REQ-CAPTURE-008: a program that ends, or says what this one never says, leaves its path without an answer, and the next one
// goes on behind it.
#[test]
fn a_looker_that_ends_is_replaced() {
    for case in [
        "*/bad) exit 3;;",
        "*/bad) kill -9 $$;;",
        "*/bad) echo '?';;",
        "*/bad) echo;;",
    ] {
        let dir = TempDir::new();
        let mut host = script(&dir, case);
        let looks = host.look_each(&["/a", "/bad", "/b", "/c"]);
        assert_eq!(
            looks,
            [at("/a"), Look::Silent, at("/b"), at("/c")],
            "{case}"
        );
        assert_eq!(lines(&dir, "started").len(), 2, "{case}");
    }
}

// REQ-CAPTURE-008: without such a program the host looks itself, as when an upgrade has removed the file of this one.
#[test]
fn a_host_without_a_looker_looks_itself() {
    let dir = TempDir::new();
    let file = fs::canonicalize(dir.path()).unwrap().join("x");
    fs::write(&file, "x").unwrap();
    let file = file.to_str().unwrap();
    put_program(dir.at("other"), "#!/bin/sh\necho hello\n", 0o755);
    for program in [dir.at("none"), dir.at("other"), "/bin/sh".to_string()] {
        let env = plain_env(Path::new("/dev/null"));
        let mut host = RealHost::new("/".into(), env, program.into(), Mode::Background);
        let missing = format!("{file}/y");
        assert_eq!(host.look_each(&[file, &missing]), [at(file), Look::Missing]);
    }
}

// REQ-NFR-004: the program is started once in a command, and not when nothing is asked. What takes a while and answers is no
// place that is gone.
#[test]
fn one_looker_is_enough() {
    let dir = TempDir::new();
    let mut host = script(&dir, "*/slow) sleep 0.3; echo -;;");
    assert_eq!(host.look_each(&[]), []);
    assert_eq!(lines(&dir, "started"), [""; 0]);
    // More than fits into a socket at once, so nobody may wait for the other to read.
    let many: Vec<String> = (0..200)
        .map(|one| format!("/{one}{}", "x".repeat(4_000)))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    looks_past_the_dead(&mut host, &many);
    assert_eq!(host.look_each(&["/slow", "/a"]), [Look::Missing, at("/a")]);
    // The system looks at none of this length.
    let long = format!("/{}", "x".repeat(4_096));
    assert_eq!(host.look_each(&[&long, "/a"]), [Look::Missing, at("/a")]);
    assert_eq!(lines(&dir, "started").len(), 1);
    let started = lines(&dir, "started");
    drop(host);
    assert!(!signal("0", &started[0]));
}

// REQ-CAPTURE-008, REQ-CAPTURE-007: the program does not have what this one holds, so the lock is free when this one ends,
// also when something of the program is left.
#[test]
fn a_looker_does_not_hold_the_lock() {
    let dir = TempDir::new();
    let left = dir.at("left");
    let lock = dir.at("lock");
    let mut host = script(
        &dir,
        &format!("*/dead) sleep 300 & echo $! > '{left}'; wait;;"),
    );
    assert_eq!(host.try_lock(&lock), Ok(Locked::Held));
    assert_eq!(host.look_each(&["/dead"]), [Look::Silent]);
    drop(host);
    let left = lines(&dir, "left");
    assert!(signal("0", &left[0]), "it is there");
    take(&mut crate::host("/"), &lock);
    signal("KILL", &left[0]);
}
