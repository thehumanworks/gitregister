//! ARCHITECTURE §5.9: a commit that a person or an agent makes while somebody runs `gitregister uninstall`, or moves the hooks
//! to the configuration with `gitregister init --hooks config`, which deletes the same files. Git looks for a
//! hook, then starts it, and its shell opens the file by its name, so a file that goes in between makes the commit fail.
//!
//! **Timing.** Each run is a new `init`, then commits without a pause until `uninstall` has ended. One window only Git could
//! close: it finds an executable file, and the file is not executable any more when Git starts it. With the bits going at a
//! random moment of one commit that was 31 of 2,800 commits, and with commits one after the other as here 2 of 640 runs (load
//! 20 to 35, both Gits). The test allows it in one run of four, so that a slower machine does not make it fail. As many runs
//! may have a commit that failed in another way after longer than the wait. The test says how many of each there were; every
//! other failure is one too many.
//!
//! The move to the configuration fell into the window in 3 of 200 runs with each Git, with hook files that had run before
//! (load 62 to 71), and has the same limit. When all four hooks went into the configuration before the files lost their bits,
//! it was 37 of 60 runs with Git 2.56.1, which starts the file only after the hook of the configuration has ended.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use e2e::transport::with_each_git;
use e2e::{Env, Repo, Sandbox};

/// How often each command runs with each Git.
const RUNS: usize = 12;

/// How many of them may have a commit that fell into the window, and how many one that was too slow to be helped.
const MOST: usize = RUNS / 4;

/// How long `uninstall` waits for a Git that found a hook before. One that needs longer to start it is not helped.
const WAIT: Duration = Duration::from_secs(1);

/// What Git says of a hook that lost its bits after Git found it.
const WINDOW: &str = "prepare-commit-msg': Permission denied";

/// A commit with the Git of `by`.
fn commit(repo: &Repo, by: &Env) -> (Option<i32>, String, Duration) {
    let start = Instant::now();
    let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
    let run = by.git_at(&repo.dir, DATE, &commit, b"");
    (run.status, run.err(), start.elapsed())
}

/// The date of all commits, in seconds.
const DATE: u64 = 1_766_430_000;

/// The runs with a commit that failed for a reason that is known.
#[derive(Default)]
struct Excused {
    in_window: usize,
    too_slow: usize,
}

/// The command that moves the hooks from files to the configuration.
const MOVE: [&str; 4] = ["init", "--no-agents", "--hooks", "config"];

/// Commits while `arguments` runs, and says how many runs had a commit that failed all the same.
/// `has_run` is whether the files of a run, given its number, have run before.
fn overlapped(git: Option<&Path>, arguments: &[&str], has_run: fn(usize) -> bool) -> Excused {
    // Only a new Git can move the hooks. An old one can be at work in the same repository, and runs the files until then.
    let is_move = arguments == MOVE;
    let sandbox = Sandbox::plain(git.filter(|_| !is_move));
    let repo = sandbox.repo("code");
    let committer = Sandbox::plain(git);
    let by = if is_move { &committer.env } else { &repo.env };
    let mut excused = Excused::default();
    for run in 0..RUNS {
        repo.register(&["init", "--hooks", "files", "--no-agents"])
            .ok();
        for _ in 0..if has_run(run) { 2 } else { 0 } {
            assert_eq!(commit(&repo, by).0, Some(0));
        }
        let mut uninstall = repo.start(arguments);
        let (mut count, mut fell, mut was_slow) = (0, false, false);
        loop {
            if uninstall.has_ended() {
                // Also with a drain for each of the commits it gets the lock in its time (ARCHITECTURE §5.1).
                uninstall.wait().ok();
                break;
            }
            let (status, said, took) = commit(&repo, by);
            count += 1;
            if status == Some(0) {
                continue;
            }
            let is_in_window = said.contains(WINDOW);
            assert!(
                is_in_window || took >= WAIT,
                "{arguments:?}, run {run}, commit {count}: {status:?} {said}"
            );
            fell |= is_in_window;
            was_slow |= !is_in_window;
        }
        assert!(count > 0);
        excused.in_window += usize::from(fell);
        excused.too_slow += usize::from(was_slow);
        let hooks = repo.git_dir().join("hooks");
        for name in [
            "prepare-commit-msg",
            "post-commit",
            "post-rewrite",
            "pre-push",
        ] {
            assert!(!hooks.join(name).exists(), "{name} is left");
            let key = format!("hook.gitregister-{name}.command");
            let found = repo.git_run(&["config", "--local", &key]);
            assert_eq!(found.status == Some(0), is_move, "{key}");
        }
        let (status, said, _) = commit(&repo, by);
        assert_eq!((status, said.as_str()), (Some(0), ""));
    }
    excused
}

/// macOS looks at a new file when it is first started, which is another window than that of one that has run.
const HALF_ARE_NEW: fn(usize) -> bool = |run| run % 2 == 1;
const NONE_IS_NEW: fn(usize) -> bool = |_| true;

/// A command, and which files have run before.
type Case<'a> = (&'a [&'a str], fn(usize) -> bool);

/// Runs each command with each Git, and allows as many runs with a commit that failed as is said above.
fn check(commands: &[Case<'_>]) {
    with_each_git(|git| {
        std::thread::scope(|scope| {
            for (arguments, has_run) in commands {
                scope.spawn(move || {
                    let Excused {
                        in_window,
                        too_slow,
                    } = overlapped(git, arguments, *has_run);
                    let said = format!(
                        "{arguments:?}: of {RUNS} runs, {in_window} with a commit in the window that only Git can close, {too_slow} with one that failed after more than {WAIT:?}"
                    );
                    // The output of a test that passes is not shown, but for what is written here directly.
                    let _ = writeln!(std::io::stderr(), "{said}");
                    assert!(in_window <= MOST && too_slow <= MOST, "{said}");
                });
            }
        });
    });
}

// REQ-CAPTURE-008, REQ-INST-004: the commit of somebody would fail with "died of signal 9" or "No such file or directory".
#[test]
fn a_commit_during_uninstall_does_not_fail() {
    check(&[
        (&["uninstall"], HALF_ARE_NEW),
        (&["uninstall", "--delete-data"], HALF_ARE_NEW),
    ]);
}

// REQ-CAPTURE-008, REQ-INST-001: the same when `init` deletes the files, because the hooks are in the configuration now.
#[test]
fn a_commit_during_a_move_to_the_configuration_does_not_fail() {
    check(&[(&MOVE, HALF_ARE_NEW), (&MOVE, NONE_IS_NEW)]);
}
