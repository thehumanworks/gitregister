//! What a range may be, and a Git that fails while it is asked about one (ARCHITECTURE section 7.5).

use register_core::json::Json;
use register_host::{GitVersion, Output};

use crate::machines::{Writes, watched};
use crate::{Fixture, git, real, run_on};

const KEY: &str = "my-agent:run_42";

fn with_link() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", KEY]);
    git(&fixture.code, &["tag", "content", "HEAD:file"]);
    git(&fixture.code, &["tag", "-a", "-m", "x", "noted", "HEAD~1"]);
    fixture
}

// REQ-QUERY-001, REQ-QUERY-005, REQ-NFR-007: Git lists the whole history for a range whose excluded end is a file or a
// directory. Both ends are looked at, whatever Git lists.
#[test]
fn a_range_with_an_end_that_is_no_commit_is_refused() {
    let fixture = with_link();
    for name in [
        "HEAD:file..HEAD",
        "HEAD^{tree}..HEAD",
        "content..HEAD",
        "content..",
        "HEAD~1..HEAD:file",
        "HEAD:file..HEAD^{tree}",
    ] {
        let says = format!(
            "gitregister: '{name}' names no commit of this repository. Look for it with 'git log --all --oneline'.\n"
        );
        for arguments in [
            &["show", name][..],
            &["show", "HEAD", name],
            &["sessions", name],
            &["sessions", name, "--path", "file"],
            &["log", name],
            &["log", name, "--agent-only"],
            &["stats", name],
            &["export", "--format", "agent-trace", name],
        ] {
            assert_eq!(fixture.refused(arguments), says, "{arguments:?}");
        }
    }
    // Git itself takes no such end where both sides are looked for.
    for name in ["HEAD:file...HEAD", "HEAD...HEAD^{tree}", "content...HEAD"] {
        for command in ["show", "log", "sessions"] {
            let err = fixture.refused(&[command, name]);
            assert!(err.contains(&format!("the commits of '{name}'")), "{err}");
        }
    }
}

// REQ-NFR-008, REQ-QUERY-001, REQ-INST-005, REQ-FORGE-005, REQ-FORGE-001: a name that could be an option for Git names nothing, for every command that takes
// one. Git is not given such a name, and nobody is told of a fault of the program.
#[test]
fn a_name_that_looks_like_an_option_names_nothing() {
    let fixture = with_link();
    // `forge` looks for its project first, and asks this host nothing.
    let url = "https://forge.invalid/group/project.git";
    git(&fixture.code, &["remote", "add", "origin", url]);
    git(&fixture.code, &["config", "register.forge", "github"]);
    let before = fixture.everything();
    for name in [
        "-",
        "--",
        "-n1",
        "-o",
        "-ox",
        "--all",
        "--stdin",
        "--output",
        "--output=x",
        "--exec=x",
        "--textconv",
        "--objects",
        "--end-of-options",
        "--output=x..HEAD",
        "--output=x...HEAD",
        "-..HEAD",
        "HEAD..--output=x",
        "HEAD...--output=x",
        "..--output=x",
        "^--output=x",
        "HEAD^--output=x",
    ] {
        let is_option = name.starts_with('-');
        for arguments in [
            &["show", "--", name][..],
            &["show", "--", "HEAD", name],
            &["log", "--", name],
            &["log", "--agent-only", "--", name],
            &["stats", "--", name],
            &["export", "--format", "agent-trace", "--", name],
            &["sessions", "--", name],
            &["sessions", "--path", "file", "--", name],
            &["blame", "--", name, "file"],
            &["why", "--", name, "file:1"],
            &["resolve", "--", name],
            &["resolve", "--write", "--", "HEAD", name],
            &["resolve", "--from", name, "HEAD"],
            &["forge", "sync", "--", name],
            &["link", "--", name, KEY],
            &["unlink", "--", name, KEY],
        ] {
            let mut machine = watched(real(&fixture.code));
            machine.writes = Writes::Never;
            let ran = run_on(arguments, &mut machine);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{arguments:?}");
            let expected = [
                format!(
                    "gitregister: '{name}' names no commit of this repository. Look for it with 'git log --all --oneline'.\n"
                ),
                format!("gitregister: Git cannot list the commits of '{name}'. "),
            ];
            let is_said =
                ran.err == expected[0] || (!is_option && ran.err.starts_with(&expected[1]));
            assert!(is_said, "{arguments:?}: {}", ran.err);
            // The others stand in calls of its own, such as `--all`.
            let given = machine.calls.iter().find(|call| call.contains(name));
            assert!(
                !is_option || !name.contains('=') || given.is_none(),
                "{given:?}"
            );
        }
        // The name is the number of a request here, and no program is started for it.
        let mut machine = watched(real(&fixture.code));
        machine.writes = Writes::Never;
        let ran = run_on(&["forge", "comment", "--", name], &mut machine);
        let says = format!(
            "gitregister: '{name}' is not the number of a pull request. Give the number alone.\n"
        );
        assert_eq!((ran.status, ran.err), (2, says));
        let given = machine.calls.iter().find(|call| call.contains("=x"));
        assert!(given.is_none(), "{given:?}");
    }
    assert!(fixture.everything() == before, "something was written");
}

// REQ-QUERY-001, REQ-QUERY-005: the forms that a range may have. Each is one argument.
#[test]
fn the_forms_of_a_range() {
    let fixture = with_link();
    let count = |arguments: &[&str], member: &str| {
        let json = fixture.run(&[arguments, &["--json"]].concat()).json();
        json.get(member).unwrap().as_array().unwrap().len()
    };
    for (range, shown, listed) in [
        ("HEAD~1..HEAD", 1, 1),
        ("HEAD~1..", 1, 1),
        ("..HEAD~1", 0, 0),
        ("HEAD~1...HEAD", 1, 1),
        ("noted..HEAD", 1, 1),
        ("HEAD^{commit}..HEAD", 0, 0),
    ] {
        assert_eq!(count(&["show", range], "commits"), shown, "{range}");
        assert_eq!(count(&["sessions", range], "sessions"), listed, "{range}");
        assert_eq!(count(&["log", range], "commits"), shown, "{range}");
    }
    // `log` and `sessions` take what else stands for a set of commits.
    for (range, listed, logged) in [
        ("HEAD", 1, 2),
        ("noted", 0, 1),
        ("HEAD^@", 0, 1),
        ("HEAD^!", 1, 1),
        ("HEAD^-", 1, 1),
        ("^HEAD", 0, 0),
    ] {
        assert_eq!(count(&["log", range], "commits"), logged, "{range}");
        assert_eq!(count(&["sessions", range], "sessions"), listed, "{range}");
    }
    // Two revisions in one argument are none, and options are not taken.
    for range in ["^HEAD~1 HEAD", "--all", "--not HEAD"] {
        for command in ["show", "log", "sessions"] {
            let ran = fixture.run(&[command, "--", range]);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{range}");
        }
    }
}

// REQ-NFR-007, REQ-QUERY-005: a Git that fails, and prints nothing, has not said that nothing is there; and one that prints
// something else has not said anything.
#[test]
fn an_answer_of_git_counts_only_when_it_is_one() {
    let fixture = with_link();
    let id = fixture.id("HEAD");
    let of_commit = "Code: git cat-file --batch-check";
    let of_ends = "rev-parse --revs-only";
    let of_shallow = "--is-shallow-repository";
    let of_config = "config --get-regexp";
    let two = format!("{id} commit 200\n{id} commit 200\n");
    let [kind, name, size, more] = [
        format!("{id} commit\n"),
        "HEAD commit 200\n".to_string(),
        format!("{id} commit many\n"),
        format!("{id} commit 200 more\n"),
    ];
    let cases: [(&str, &[&str], &[&str]); 7] = [
        (
            of_ends,
            &["sessions", "HEAD~1..HEAD"],
            &["", "content\n", "^\n", &id[..39]],
        ),
        (
            of_commit,
            &["show", "HEAD~1..HEAD"],
            &["", "\n", "nonsense\n", &kind, &two[..two.len() / 2]],
        ),
        (
            of_ends,
            &["log", "HEAD"],
            &["", "content\n", "^\n", &id[..39]],
        ),
        (
            of_shallow,
            &["log", "HEAD"],
            &["", "--is-shallow-repository\n", "true"],
        ),
        (
            of_shallow,
            &["sessions", "HEAD"],
            &["", "--is-shallow-repository\n", "true\nfalse\n", "true"],
        ),
        (
            of_commit,
            &["show", &id],
            &["", "nonsense\n", &kind, &name, &size, &more, &two],
        ),
        (of_config, &["show", "HEAD"], &[]),
    ];
    for (command, arguments, wrong) in cases {
        let run = |answer: Option<(i32, &str)>| {
            let mut machine = watched(real(&fixture.code));
            // Old enough to be asked whether this is a partial clone.
            let git_version = GitVersion {
                major: 2,
                minor: 44,
            };
            machine.layout.as_mut().unwrap().git_version = git_version;
            machine.instead = Vec::from_iter(answer.map(|(status, stdout)| {
                let stderr = Vec::new();
                let stdout = stdout.into();
                let output = Output {
                    status,
                    stdout,
                    stderr,
                };
                (command, output)
            }));
            run_on(arguments, &mut machine)
        };
        let right = run(None);
        assert_eq!((right.status, right.err.as_str()), (0, ""));
        for status in [2, 128] {
            for printed in ["", "true\n"] {
                let ran = run(Some((status, printed)));
                assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{command}");
                let operation = command.trim_start_matches("Code: git ");
                let operation = operation.split(' ').next().unwrap();
                let operation = operation.replace("--is-shallow-repository", "rev-parse");
                let says = format!("`git {operation}` failed with status {status}. Check ");
                assert!(ran.err.contains(&says), "{command}: {}", ran.err);
            }
        }
        for printed in wrong {
            let ran = run(Some((0, printed)));
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{printed:?}");
            let says = "gave an answer that gitregister does not understand";
            assert!(ran.err.contains(says), "{command} {printed:?}: {}", ran.err);
        }
    }

    // `git config` says with status 1 that there is no such key.
    let ran = fixture.run(&["show", "HEAD", "--json"]);
    assert_eq!(ran.json().get("rangeIsCut"), Some(&Json::Bool(false)));
}
