//! A call that a person added to a hook in the repository's own hooks directory, and a hook that only prints the words.

use super::shared::{captures, events, install_in_config, sections, two};
use super::{World, for_bash, lines, read};
use crate::doctor::expect;

const INIT: Option<&str> = Some("gitregister init");
/// The same where the agents were left out.
const WITHOUT_AGENTS: Option<&str> = Some("gitregister init --no-agents");

/// Puts a call into the hook as a person would, and gives the text of the hook.
fn add_call(world: &World) -> String {
    let script = format!(
        "#!/bin/sh\n\"{}\" hook post-commit </dev/null\n",
        world.program()
    );
    world.put(&world.hook("post-commit"), script.as_bytes(), 0o755);
    script
}

/// Whether `init` left the hook, with words that say why.
#[track_caller]
fn assert_left(world: &World, out: &str, word: &str) {
    let left = lines(out, word);
    let hook = world.hook("post-commit");
    assert!(
        left.len() == 1 && left[0].trim_start().starts_with(&hook),
        "{out}"
    );
    let why = "it calls gitregister already, in a line that was added by hand";
    assert!(left[0].contains(why), "{out}");
}

// REQ-INST-001, REQ-INST-003: the call is the way of its hook, whatever way the others get.
#[test]
fn nothing_is_put_beside_a_call_that_was_added_by_hand() {
    for (way, set) in [
        (&[][..], 3),
        (&["--hooks", "config"], 3),
        (&["--hooks", "config", "--shared-hooks"], 3),
        (&["--hooks", "files"], 0),
    ] {
        let world = World::new();
        let script = add_call(&world);
        let init = [&["init", "--no-agents"], way].concat();
        for _ in 0..2 {
            let out = world.ok(&init);
            assert!(captures(&world), "{out}");
            assert_eq!(sections(&world), set, "{out}");
            assert!(!read(&world.dir.at("code/.git/config")).contains("gitregister-post-commit"));
            assert_left(&world, &out, "left");
            assert_eq!(read(&world.hook("post-commit")), script);
            expect(&world.run(&["doctor"]), "git hooks", "ok", "", None);
        }
    }
}

// REQ-INST-001, REQ-INST-003: a call that came after `init`.
#[test]
fn init_takes_its_section_away_beside_a_call_that_was_added_by_hand() {
    let world = World::new();
    world.ok(&["init", "--no-agents", "--hooks", "config"]);
    assert_eq!(sections(&world), 4);
    let script = add_call(&world);
    let ran = world.run(&["doctor"]);
    let twice = "installed twice, as files and in the configuration: post-commit";
    expect(&ran, "git hooks", "fail", twice, WITHOUT_AGENTS);
    assert_eq!(ran.status, 1);

    let plan = world.ok(&["init", "--no-agents", "--dry-run"]);
    assert_left(&world, &plan, "would leave");
    assert_eq!(lines(&plan, "would remove from").len(), 1, "{plan}");
    assert_eq!(sections(&world), 4);

    let out = world.ok(&["init", "--no-agents"]);
    assert_eq!(sections(&world), 3, "{out}");
    assert_left(&world, &out, "left");
    assert_eq!(lines(&out, "removed from").len(), 1, "{out}");
    assert_eq!(read(&world.hook("post-commit")), script);
    let ran = world.run(&["doctor"]);
    expect(&ran, "git hooks", "ok", "1 in ", None);
    assert_eq!(ran.status, 0);
    assert!(captures(&world));
}

/// A line that a person added.
fn call(world: &World) -> String {
    format!("\"{}\" hook post-commit </dev/null\n", world.program())
}

const LINES_AND_CALL: &str =
    "installed twice, by the lines of init and by a call that was added by hand: post-commit";

// REQ-INST-001, REQ-INST-003: a call that came after the lines of `init`, in the same file. The call stays.
#[test]
fn init_takes_its_lines_away_beside_a_call_that_was_added_by_hand() {
    // Git runs this hook, and a system need not have `/bin/bash`.
    for theirs in ["", &format!("{}\ntrue\n", for_bash())] {
        for (way, set) in [
            (&["--hooks", "files"][..], 0),
            (&["--hooks", "config"], 3),
            (&[], 3),
        ] {
            let world = World::new();
            let hook = world.hook("post-commit");
            if !theirs.is_empty() {
                world.put(&hook, theirs.as_bytes(), 0o755);
            }
            world.ok(&["init", "--no-agents", "--hooks", "files"]);
            assert_eq!(events(&world), 1);
            let both = read(&hook) + &call(&world);
            world.put(&hook, both.as_bytes(), 0o755);
            assert_eq!(events(&world), 2);
            let ran = world.run(&["doctor"]);
            // The hooks are in files because somebody asked for that.
            let fix = Some("gitregister init --hooks files --no-agents");
            expect(&ran, "git hooks", "fail", LINES_AND_CALL, fix);
            assert_eq!(ran.status, 1);

            let init = [&["init", "--no-agents"], way].concat();
            let plan = world.ok(&[&init[..], &["--dry-run"]].concat());
            assert_left(&world, &plan, "would leave");
            assert_eq!(read(&hook), both);

            for round in 0..2 {
                let out = world.ok(&init);
                assert_eq!(events(&world), 1, "{out}");
                assert_left(&world, &out, "left");
                let removed = lines(&out, "removed from");
                assert_eq!(removed, [&hook; 1][round..], "{out}");
                let first = if theirs.is_empty() {
                    "#!/bin/sh\n"
                } else {
                    theirs
                };
                assert_eq!(read(&hook), format!("{first}{}", call(&world)));
                assert_eq!(sections(&world), set, "{out}");
                let ran = world.run(&["doctor"]);
                expect(&ran, "git hooks", "ok", "", None);
            }
        }
    }
}

// REQ-INST-004: `uninstall` takes its lines and leaves the call beside them.
#[test]
fn uninstall_takes_its_lines_away_beside_a_call_that_was_added_by_hand() {
    let world = World::new();
    let hook = world.hook("post-commit");
    world.ok(&["init", "--no-agents", "--hooks", "files"]);
    let both = read(&hook) + &call(&world);
    world.put(&hook, both.as_bytes(), 0o755);
    let out = world.ok(&["uninstall"]);
    assert_eq!(events(&world), 1, "{out}");
    assert_eq!(lines(&out, "removed from"), [&hook], "{out}");
    let left = lines(&out, "left");
    assert!(left.len() == 1 && left[0].starts_with(&hook), "{out}");
    assert_eq!(read(&hook), format!("#!/bin/sh\n{}", call(&world)));
}

// REQ-INST-001, REQ-INST-003: the same in a directory that other repositories use. Without the option nothing in it is
// changed, and `init` says what is wrong and how to end it.
#[test]
fn lines_and_a_call_in_a_shared_hook_are_said() {
    let again = "gitregister init --hooks files --shared-hooks";
    let fix = format!("{again} --no-agents");
    for (way, set) in [("files", 0), ("config", 3)] {
        let ([first, second], shared) = two("--global");
        install_in_config(&second, &shared, "--global");
        // Lines alone: a plain `init` mends that.
        let as_files = "installed twice, as files and in the configuration: prepare-commit-msg, post-commit, post-rewrite, pre-push";
        expect(
            &second.run(&["doctor"]),
            "git hooks",
            "fail",
            as_files,
            WITHOUT_AGENTS,
        );
        let hook = format!("{shared}/post-commit");
        let both = read(&hook) + &call(&first);
        second.put(&hook, both.as_bytes(), 0o755);
        assert_eq!((events(&first), events(&second)), (2, 3));
        let ran = second.run(&["doctor"]);
        expect(&ran, "git hooks", "fail", LINES_AND_CALL, Some(&fix));
        assert!(ran.out.contains(&format!("{as_files}; ")), "{}", ran.out);

        let hooks = crate::everything(&shared);
        for _ in 0..2 {
            let out = second.ok(&["init", "--no-agents"]);
            assert_eq!(crate::everything(&shared), hooks);
            assert_eq!(events(&second), 2, "{out}");
            assert_eq!(sections(&second), 0, "{out}");
            let left = lines(&out, "left");
            let left: Vec<&&str> = left.iter().filter(|line| line.starts_with(&hook)).collect();
            assert_eq!(left.len(), 1, "{out}");
            assert!(
                left[0].contains("so everything it notes is noted twice"),
                "{out}"
            );
            assert!(left[0].contains(&format!("'{again}'")), "{out}");
            let ran = second.run(&["doctor"]);
            expect(&ran, "git hooks", "fail", LINES_AND_CALL, Some(&fix));
        }

        let out = second.ok(&["init", "--no-agents", "--hooks", way, "--shared-hooks"]);
        assert_eq!((events(&first), events(&second)), (1, 1), "{out}");
        assert_eq!(read(&hook), format!("#!/bin/sh\n{}", call(&first)));
        assert_eq!(sections(&second), set, "{out}");
        assert!(!out.contains("noted twice"), "{out}");
        expect(&second.run(&["doctor"]), "git hooks", "ok", "", None);
    }
}

// REQ-INST-001: files of `init` that Git no longer looks at go too, whatever way is asked for.
#[test]
fn old_files_go_when_the_call_is_in_the_directory_that_git_uses() {
    for way in [
        &["--hooks", "config"][..],
        &["--hooks", "files", "--shared-hooks"],
    ] {
        let world = World::new();
        world.ok(&["init", "--no-agents", "--hooks", "files"]);
        let shared = world.dir.at("shared");
        let script = add_call(&world);
        world.put(
            &format!("{shared}/pre-push"),
            script.replace("post-commit", "pre-push").as_bytes(),
            0o755,
        );
        world.ok(&["init", "--no-agents", "--hooks", "files"]);
        world.git(&["config", "core.hooksPath", &shared]);
        let out = world.ok(&[&["init", "--no-agents"], way].concat());
        assert_eq!(lines(&out, "left").len(), 1, "{out}");
        assert!(!std::fs::exists(world.hook("pre-push")).unwrap(), "{out}");
        assert!(captures(&world));
        expect(&world.run(&["doctor"]), "git hooks", "ok", "", None);
    }
}

// REQ-INST-001, REQ-INST-003: what a shell hook prints is no call, so the hook is installed as any other.
#[test]
fn a_hook_that_only_prints_the_words_is_not_installed() {
    let printing = b"#!/bin/sh\necho 'run: gitregister hook post-commit' >/dev/null\n";
    for (way, set) in [(&[][..], 4), (&["--hooks", "files"], 0)] {
        let world = World::new();
        world.put(&world.hook("post-commit"), printing, 0o755);
        let ran = world.run(&["doctor"]);
        expect(&ran, "git hooks", "warn", "none is installed", INIT);
        let out = world.ok(&[&["init", "--no-agents"], way].concat());
        assert!(captures(&world), "{out}");
        assert_eq!(sections(&world), set, "{out}");
        assert_eq!(lines(&out, "left").len(), 0, "{out}");
        let ran = world.run(&["doctor"]);
        expect(&ran, "git hooks", "ok", "all 4 in", None);
        assert_eq!(ran.status, 0);
        let out = world.ok(&["uninstall"]);
        assert_eq!(lines(&out, "left").len(), 0, "{out}");
        assert_eq!(read(&world.hook("post-commit")).as_bytes(), printing);
        assert!(!captures(&world));
    }
}

// REQ-INST-004: `uninstall` did not add the call, so it leaves it, and says where it is and what it still does.
#[test]
fn uninstall_says_where_a_call_is_that_was_added_by_hand() {
    let still = "Commits here are still noted there, by the hooks that were left; 'gitregister pause' stops that.";
    for is_shared in [false, true] {
        let world = World::new();
        let mut hook = world.hook("post-commit");
        let script = add_call(&world);
        if is_shared {
            hook = world.dir.at("shared/post-commit");
            world.put(&hook, script.as_bytes(), 0o755);
            world.git(&["config", "core.hooksPath", &world.dir.at("shared")]);
        }
        world.ok(&["init", "--no-agents"]);
        for option in [None, Some("--shared-hooks")] {
            let args: Vec<&str> = ["uninstall"].into_iter().chain(option).collect();
            let out = world.ok(&args);
            let left = lines(&out, "left");
            assert!(left.len() == 1 && left[0].starts_with(&hook), "{out}");
            let why =
                "it calls gitregister in a line that was added by hand; take that line out by hand";
            assert!(left[0].contains(why), "{out}");
            assert!(out.contains(still), "{out}");
            assert_eq!(read(&hook), script);
            assert_eq!(sections(&world), 0);
            assert!(captures(&world));
        }
        let out = world.ok(&["uninstall", "--delete-data"]);
        assert_eq!(lines(&out, "left").len(), 1, "{out}");
        assert!(!out.contains(still), "{out}");
        assert_eq!(read(&hook), script);
    }
}
