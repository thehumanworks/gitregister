//! The place of a test is no part of a repository that the temporary directory lies in. This is about the harness.

use e2e::transport::{OLD_GIT, with_each_git};
use e2e::{Sandbox, Started};

/// Says to the second process that it is one.
const INNER: &str = "GITREGISTER_E2E_INNER";

// REQ-CAPTURE-008: on 2026-12-23 the tests made a register and hooks in the repository of this project.
#[test]
fn a_repository_around_the_tests_stays_as_it_is() {
    let sandbox = Sandbox::new();
    let outer = sandbox.repo("outer");
    let temporary = outer.dir.join("tmp");
    std::fs::create_dir(&temporary).unwrap();
    let before = outer.picture();
    let this = std::env::current_exe().unwrap();
    let mut command = sandbox.env.command(this, &outer.dir);
    command
        .args(["--exact", "inner", "--nocapture"])
        .env(INNER, "1")
        .env("TMPDIR", &temporary)
        .envs(std::env::var_os(OLD_GIT).map(|old| (OLD_GIT, old)));
    let run = Started::new(command, b"").wait();
    let register = outer.register_dir();
    assert!(!register.exists(), "a register\n{}", run.describe());
    before.assert_same(&outer.picture());
    assert_eq!(run.status, Some(0), "{}", run.describe());
    run.says("1 passed");
}

/// Not a test of its own: the body of the second process. Otherwise it does nothing.
#[test]
fn inner() {
    if std::env::var_os(INNER).is_none() {
        return;
    }
    with_each_git(|git| {
        let mut found = Vec::new();
        let sandbox = Sandbox::plain(git);
        let below = sandbox.path("below");
        std::fs::create_dir(&below).unwrap();
        // The directory of the test itself is such a place too.
        for place in [below, sandbox.path("")] {
            let stop = format!(
                r#"{{"session_id":"0f8e1c52-6a3b-4d7e-9b10-2c4d5e6f7a8b","transcript_path":"{0}/t.jsonl","cwd":"{0}","hook_event_name":"Stop"}}"#,
                e2e::text(&place)
            );
            for (args, input, status) in [
                (&["init"][..], "", 2),
                (&["show", "HEAD"], "", 2),
                (&["status"], "", 2),
                // These have nothing to say to anybody. What they find is seen in the repository outside.
                (&["drain"], "", 0),
                (&["hook", "post-commit"], "", 0),
                (&["hook", "agent", "claude-code"], &stop, 0),
            ] {
                let command = sandbox.env.register_command(&place, args);
                let run = Started::new(command, input.as_bytes()).wait();
                if run.status != Some(status) {
                    found.push(run.describe());
                }
            }
            let set = ["config", "register.inner", "x"];
            let run = sandbox.env.git_at(&place, 0, &set, b"");
            if run.status == Some(0) {
                found.push(run.describe());
            }
        }
        assert!(
            found.is_empty(),
            "found a repository:\n{}",
            found.join("\n")
        );
    });
}
