//! The evidence `tool-commit`.

use std::time::{Duration, Instant};

use register_core::ids::CommitId;
use register_core::link::Call;

use crate::case::{Case, ID, SHOWN, call, edit, time, words};

const ONE: &str = "claude-code:one";
const TWO: &str = "codex:two";
const YES: &str = "agent tool-commit";
const NOT_RUNNING: &str = "NotRunning NoMarker NoEdit";
const NOT_GIT: &str = "NotGit NoMarker NoEdit";
const OTHER_COMMIT: &str = "OtherCommit NoMarker NoEdit";
const SEVERAL: &str = "SeveralSessions NoMarker NoEdit";

fn of(calls: &[Call<'_>]) -> String {
    Case::new().session(ONE, &[], calls).of(ONE)
}

fn shows<'a>(call: Call<'a>, output: &str) -> Call<'a> {
    Call {
        output: Some(words(output)),
        ..call
    }
}

// REQ-LINK-007: call start <= commit time <= call end. The commit is at 100.
#[test]
fn the_call_runs_at_the_time_of_the_commit() {
    let cases = [
        (90, 110, YES),
        (100, 110, YES),
        (90, 100, YES),
        (100, 100, YES),
        (101, 110, NOT_RUNNING),
        (90, 99, NOT_RUNNING),
        // A clock that went back shows nothing.
        (110, 90, NOT_RUNNING),
    ];
    for (start, end, expected) in cases {
        let named = call(start, end, "git commit");
        assert_eq!(of(&[named]), expected, "{start} {end}");
        // The commit ID in the output does not replace the time.
        let shown = shows(call(start, end, "make"), SHOWN);
        assert_eq!(of(&[shown]), expected, "{start} {end}");
    }
}

// REQ-LINK-007: a call without an end runs until the last time of the transcript. One without a start is only known to
// run at its end, and one without any later time only at its start.
#[test]
fn a_call_with_a_missing_time_runs_when_the_transcript_shows_it() {
    let cases = [
        (Some(90), None, Some(110), YES),
        (Some(90), None, Some(100), YES),
        (Some(90), None, Some(99), NOT_RUNNING),
        (Some(101), None, Some(110), NOT_RUNNING),
        (Some(100), None, None, YES),
        (Some(99), None, None, NOT_RUNNING),
        (None, Some(100), Some(110), YES),
        (None, Some(101), Some(110), NOT_RUNNING),
        (None, Some(99), Some(110), NOT_RUNNING),
        (None, None, Some(100), NOT_RUNNING),
        (None, None, None, NOT_RUNNING),
        // The end that the call has counts, not the last time.
        (Some(90), Some(95), Some(110), NOT_RUNNING),
    ];
    for (start, end, last, expected) in cases {
        let call = Call {
            start: start.map(time),
            end: end.map(time),
            ..call(0, 0, "git commit")
        };
        let mut case = Case::new().session(ONE, &[], &[call]);
        case.sessions.values_mut().next().unwrap().last = last.map(time);
        assert_eq!(case.of(ONE), expected, "{start:?} {end:?} {last:?}");
    }
}

// REQ-LINK-007: the word `git` and, anywhere later, a word of a command that commits.
#[test]
fn the_command_names_a_git_command_that_commits() {
    let accepted = [
        "git commit",
        "git merge x",
        "git cherry-pick x",
        "git revert x",
        "git rebase main",
        "git am < x",
        "git pull",
        "git stash",
        "git -C x commit",
        "GIT_AUTHOR_NAME=a git commit",
        "(cd x && git commit)",
        "git add . ; git commit -m \"a|b\"",
        "`git commit`",
        "$(git commit)",
        "sh -c 'git commit'",
        "sh -c \"git commit\"",
        "a|git commit|b",
        "a&git commit&b",
        "a;git commit;b",
        "a\ngit\tcommit\r\n",
        "git status && make && git commit",
        "commit git commit",
        // It is a heuristic: these commit nothing and are accepted.
        "echo git commit",
        "git log --grep commit",
        "git push; commit",
    ];
    for command in accepted {
        assert_eq!(of(&[call(90, 110, command)]), YES, "{command}");
    }
    let refused = [
        "",
        "git",
        "commit",
        "commit git",
        "gitk commit",
        "digit commit",
        "GIT commit",
        "git Commit",
        "git commits",
        "git commit-tree x",
        "git recommit",
        "git-commit",
        "git -mcommit",
        "git,commit",
        "git log",
        "git push",
        "make test",
        // Not seen, as the rule is written. The output often has the commit ID then.
        "/usr/bin/git commit",
        "git ci",
    ];
    for command in refused {
        assert_eq!(of(&[call(90, 110, command)]), NOT_GIT, "{command}");
    }
}

// REQ-LINK-007: a call that does not say what it ran is judged by its output.
#[test]
fn a_call_without_a_command_or_an_output_shows_nothing() {
    let silent = Call {
        commits: false,
        ..call(90, 110, "")
    };
    assert_eq!(of(&[silent]), NOT_GIT);
    assert_eq!(of(&[shows(silent, SHOWN)]), YES);
}

// REQ-NFR-004: the time grows with the length of the command, not with its square.
#[test]
fn a_command_of_a_mebibyte_is_read_in_one_pass() {
    let long = "git ".repeat(1 << 18);
    let start = Instant::now();
    assert_eq!(of(&[call(90, 110, &long)]), NOT_GIT);
    assert_eq!(of(&[call(90, 110, &(long + "commit"))]), YES);
    assert_eq!(of(&[call(90, 110, &"x".repeat(1 << 20))]), NOT_GIT);
    assert!(start.elapsed() < Duration::from_secs(20));
}

// REQ-LINK-007: or the output has the first 7 or more characters of the commit ID.
#[test]
fn the_output_has_the_commit_id() {
    let whole = format!("commit {ID}");
    let longer = format!("{ID}0");
    let cases = [
        ("[main 3f78685] x", YES),
        ("3f78685", YES),
        ("[main 3f786850e387] x", YES),
        (&whole, YES),
        (&longer, NOT_GIT),
        ("[main 3f7868] x", NOT_GIT),
        ("[main f786850e387550] x", NOT_GIT),
        // Another program may write it in capital letters.
        ("[main 3F78685] x", YES),
        // The word is the start of the ID, and not only its first digits.
        ("[main 3f78684] y 3f7868500", NOT_GIT),
        ("a3f78685", NOT_GIT),
        ("x3f78685x", YES),
        ("[main 3f78684] x", NOT_GIT),
        ("", NOT_GIT),
    ];
    for (output, expected) in cases {
        let call = shows(call(90, 110, "./release.sh"), output);
        assert_eq!(of(&[call]), expected, "{output}");
    }
    // A repository with SHA-256.
    let made = shows(call(90, 110, "make"), "ok abcdef0");
    let mut case = Case::new().session(ONE, &[], &[made]);
    case.commit.id = CommitId::new(&"abcdef01".repeat(8)).unwrap();
    assert_eq!(case.of(ONE), YES);
}

// REQ-LINK-006, REQ-LINK-007, REQ-LINK-008: the output of a call says which commits it made, and then the words of its
// command are no evidence for another commit of the same second. Without such a line they count.
#[test]
fn a_call_that_names_its_commits_is_no_evidence_for_another() {
    const OTHER: &str = "9b2d4c61e387550fdab836ed7e6dc881de23001b";
    let both = "[main 3f78685] a\n 1 file changed\n[main 9b2d4c6] b\n";
    let two = "git commit -m a && git commit -m b";
    let cases = [
        ("git commit -m a", Some(SHOWN), [YES, OTHER_COMMIT]),
        ("git commit", Some("[main 9b2d4c6] b"), [OTHER_COMMIT, YES]),
        // Cut to nothing, or still open.
        ("git commit -m a", Some(""), [YES, YES]),
        ("git commit -m a", None, [YES, YES]),
        // An ID outside such a line says nothing about what the call made.
        ("git rebase main", Some("Updating 1234567"), [YES, YES]),
        ("git commit", Some("see [main 1234567] x"), [YES, YES]),
        (two, Some(both), [YES, YES]),
        // The ID of the commit counts anywhere in the output, also beside a line that names another one.
        (two, Some("[main 3f78685] a\n9b2d4c6 b"), [YES, YES]),
        // The output alone, for a command without the words.
        ("./release.sh", Some(SHOWN), [YES, NOT_GIT]),
        // Intended (ARCHITECTURE section 5.2, row `tool-commit`): nothing tells a line of this shape that is not Git's, or
        // that is about another repository, from Git's own line here. The call counts as one that names its commits.
        (
            "git commit -q -m a",
            Some("[worker 1234567] started"),
            [OTHER_COMMIT, OTHER_COMMIT],
        ),
        (
            "git -C ../other commit -m c; git commit -q -m a",
            Some("[main 7654321] c"),
            [OTHER_COMMIT, OTHER_COMMIT],
        ),
        // Git's line for the commit counts beside it.
        (
            "git commit -m a",
            Some("[worker 1234567] started\n[main 3f78685] a"),
            [YES, OTHER_COMMIT],
        ),
    ];
    for (command, output, expected) in cases {
        let call = Call {
            output: output.map(words),
            ..call(90, 110, command)
        };
        let decided = [ID, OTHER].map(|id| {
            let mut case = Case::new().session(ONE, &[], &[call]);
            case.commit.id = CommitId::new(id).unwrap();
            case.of(ONE)
        });
        assert_eq!(decided, expected, "{command} {output:?}");
    }
}

// REQ-LINK-008: a call that made another commit is no rival of the session that made this one, and takes nothing from the
// other calls of its own session.
#[test]
fn a_call_that_names_another_commit_leaves_the_evidence_to_others() {
    let plain = call(90, 110, "git commit");
    let named = shows(plain, "[main 9b2d4c6] b");
    let case = Case::new()
        .session(ONE, &[], &[named])
        .session(TWO, &[], &[plain]);
    assert_eq!([ONE, TWO].map(|name| case.of(name)), [OTHER_COMMIT, YES]);
    assert_eq!(of(&[named, plain]), YES);
    let test = call(90, 110, "cargo test");
    assert_eq!(of(&[named, test]), OTHER_COMMIT);
    assert_eq!(of(&[test, named]), OTHER_COMMIT);
}

// REQ-LINK-007: a person commits while the agent's tests run.
#[test]
fn a_long_command_without_git_is_no_evidence() {
    assert_eq!(of(&[call(10, 1000, "cargo test")]), NOT_GIT);
    assert_eq!(of(&[]), "NoCall NoMarker NoEdit");
}

// REQ-LINK-007: each call is judged by itself.
#[test]
fn two_overlapping_calls_do_not_make_one_commit() {
    // One runs at the time and names no Git command; the other names one and does not run.
    let calls = [call(10, 1000, "cargo test"), call(95, 99, "git commit")];
    assert_eq!(of(&calls), NOT_GIT);
    let calls = [call(10, 1000, "cargo test"), call(95, 105, "git commit")];
    assert_eq!(of(&calls), YES);
    // Two that qualify are one session, not two.
    let calls = [call(10, 1000, "git pull"), call(95, 105, "git commit")];
    assert_eq!(of(&calls), YES);
}

// REQ-LINK-008: two sessions at once.
#[test]
fn the_commit_id_tells_two_sessions_apart() {
    let plain = call(90, 110, "git commit");
    let shown = shows(plain, SHOWN);
    let test = call(90, 110, "cargo test");
    let late = shows(call(101, 110, "git log"), SHOWN);
    let away = Call {
        cwd: Some("/work/side"),
        ..shown
    };
    let cases: &[(&[Call<'_>], &[Call<'_>], [&str; 2])] = &[
        (&[plain], &[plain], [SEVERAL, SEVERAL]),
        (&[shown], &[plain], [YES, SEVERAL]),
        (&[plain], &[shown], [SEVERAL, YES]),
        (&[shown], &[shown], [SEVERAL, SEVERAL]),
        // One that does not qualify is no rival.
        (&[plain], &[test], [YES, NOT_GIT]),
        (&[plain], &[late], [YES, NOT_RUNNING]),
        (&[plain], &[away], [YES, "OtherWorktree NoMarker NoEdit"]),
        // The ID has to be in the output of a call that ran at the time.
        (&[plain, late], &[plain], [SEVERAL, SEVERAL]),
        // Any call that ran at the time can show it, whatever the order.
        (&[plain, shown], &[plain], [YES, SEVERAL]),
        (&[shown, plain], &[plain], [YES, SEVERAL]),
        (&[shown, test], &[plain, plain], [YES, SEVERAL]),
    ];
    for (one, two, expected) in cases {
        let case = Case::new().session(ONE, &[], one).session(TWO, &[], two);
        assert_eq!([ONE, TWO].map(|name| case.of(name)), *expected);
    }
    // Of three, one with the ID; and two with it, which leaves none.
    const THREE: &str = "codex:three";
    for (first, expected) in [(plain, [SEVERAL, YES, SEVERAL]), (shown, [SEVERAL; 3])] {
        let case = Case::new()
            .session(ONE, &[], &[first])
            .session(TWO, &[], &[shown])
            .session(THREE, &[], &[plain]);
        assert_eq!([ONE, TWO, THREE].map(|name| case.of(name)), expected);
    }
}

// REQ-LINK-006: a session that did not make the commit alone still worked on its files.
#[test]
fn a_session_without_tool_commit_can_have_files() {
    let edits = [edit(90, "/work/project/src/a.rs")];
    let calls = [call(90, 110, "git commit")];
    let case = Case::new()
        .session(ONE, &edits, &calls)
        .session(TWO, &[], &calls);
    assert_eq!(case.of(ONE), "assisted files:1");
    assert_eq!(case.of(TWO), SEVERAL);
}
