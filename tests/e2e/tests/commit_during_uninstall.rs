//! ARCHITECTURE §5.9: a commit that a person or an agent makes while somebody runs `gitregister uninstall`. Git looks for a
//! hook, then starts it, and its shell opens the file by its name, so a file that goes in between makes the commit fail.
//!
//! **Timing.** Each run is a new `init`, then commits without a pause until `uninstall` has ended. One window only Git could
//! close: it finds an executable file, and the file is not executable any more when Git starts it. With the bits going at a
//! random moment of one commit that was 31 of 2,800 commits, and with commits one after the other as here 2 of 640 runs (load
//! 20 to 35, both Gits). The test allows it in one run of four, so that a slower machine does not make it fail. As many runs
//! may have a commit that failed in another way after longer than the wait. The test says how many of each there were; every
//! other failure is one too many.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use e2e::transport::with_each_git;
use e2e::{Repo, Sandbox};

/// How often each command runs with each Git.
const RUNS: usize = 12;

/// How many of them may have a commit that fell into the window, and how many one that was too slow to be helped.
const MOST: usize = RUNS / 4;

/// How long `uninstall` waits for a Git that found a hook before. One that needs longer to start it is not helped.
const WAIT: Duration = Duration::from_secs(1);

/// What Git says of a hook that lost its bits after Git found it.
const WINDOW: &str = "prepare-commit-msg': Permission denied";

fn commit(repo: &Repo) -> (Option<i32>, String, Duration) {
    let start = Instant::now();
    let run = repo.git_run(&["commit", "-q", "--allow-empty", "-m", "x"]);
    (run.status, run.err(), start.elapsed())
}

/// The runs with a commit that failed for a reason that is known.
#[derive(Default)]
struct Excused {
    in_window: usize,
    too_slow: usize,
}

/// Commits while `arguments` runs, and says how many runs had a commit that failed all the same.
fn overlapped(git: Option<&Path>, arguments: &[&str]) -> Excused {
    let sandbox = Sandbox::plain(git);
    let repo = sandbox.repo("code");
    let mut excused = Excused::default();
    for run in 0..RUNS {
        repo.register(&["init", "--hooks", "files", "--no-agents"])
            .ok();
        // In half of the runs the hooks are new, which macOS looks at when they are first started.
        for _ in 0..(run % 2) * 2 {
            assert_eq!(commit(&repo).0, Some(0));
        }
        let mut uninstall = repo.start(arguments);
        let (mut count, mut fell, mut was_slow) = (0, false, false);
        while !uninstall.has_ended() {
            let (status, said, took) = commit(&repo);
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
        uninstall.wait().ok();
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
        }
        let (status, said, _) = commit(&repo);
        assert_eq!((status, said.as_str()), (Some(0), ""));
    }
    excused
}

// REQ-CAPTURE-008, REQ-INST-004: the commit of somebody would fail with "died of signal 9" or "No such file or directory".
#[test]
fn a_commit_during_uninstall_does_not_fail() {
    with_each_git(|git| {
        std::thread::scope(|scope| {
            let commands: [&[&str]; 2] = [&["uninstall"], &["uninstall", "--delete-data"]];
            for arguments in commands {
                scope.spawn(move || {
                    let Excused {
                        in_window,
                        too_slow,
                    } = overlapped(git, arguments);
                    let said = format!(
                        "{arguments:?}: of {RUNS} runs, {in_window} with a commit in the window that only Git can close, {too_slow} with one that failed after more than {WAIT:?}"
                    );
                    // The output of a test that passes is not shown, but for what is written here directly.
                    if in_window + too_slow > 0 {
                        let _ = writeln!(std::io::stderr(), "{said}");
                    }
                    assert!(in_window <= MOST && too_slow <= MOST, "{said}");
                });
            }
        });
    });
}
