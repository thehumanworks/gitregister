//! The trailer through real Git (REQ-LINK-005).

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::{AGENT, SESSION, Twins, Wired, call, git_in, write_program};
use crate::git;

const THREAD: &str = "019b4e6a-1f2d-7c3e-8a4b-5d6e7f809a1b";

/// The message of `HEAD`, byte for byte.
fn message(code: &str) -> Vec<u8> {
    let commit = git_in(code, &["cat-file", "commit", "HEAD"], &[]).stdout;
    let start = commit.windows(2).position(|two| two == b"\n\n").unwrap();
    commit[start + 2..].to_vec()
}

fn trailer() -> String {
    format!("Agent-Session: claude-code:{SESSION}\n")
}

/// A repository with a register in which `register.trailer` is true.
fn ready(format: &str) -> Wired {
    let wired = Wired::new(format);
    git(wired.code(), &["config", "register.trailer", "true"]);
    wired
}

// REQ-LINK-005: what an agent commits with a message on the command line has the trailer, also from below the top and in a
// linked worktree.
#[test]
fn the_commit_of_an_agent_names_its_session() {
    for format in ["sha1", "sha256"] {
        let wired = ready(format);
        let code = wired.code();
        let linked = wired.fixture.dir.at("linked");
        git(code, &["worktree", "add", "-q", &linked, "side"]);
        for (cwd, top) in [
            (code, code),
            (&format!("{code}/sub"), code),
            (&linked, &linked),
        ] {
            let args = ["commit", "-q", "--allow-empty", "-m", "one", "-m", "body"];
            let output = git_in(cwd, &args, &AGENT);
            assert_eq!((output.stdout, output.stderr), (vec![], vec![]));
            let expected = format!("one\n\nbody\n\n{}", trailer());
            assert_eq!(message(top), expected.as_bytes(), "{cwd}");
            let trailers = git(top, &["log", "-1", "--format=%(trailers:only,unfold)"]);
            assert_eq!(
                trailers.trim_end(),
                trailer().trim_end(),
                "Git reads it as one"
            );
        }
        assert_eq!(wired.log(), [""; 0]);
    }
}

// REQ-LINK-005: one trailer for each session, in the order of the providers.
#[test]
fn two_markers_make_two_trailers() {
    let wired = ready("sha1");
    let env = [("CODEX_THREAD_ID", THREAD), AGENT[0], AGENT[1]];
    let given = "one\n\nSigned-off-by: A <a@example.com>";
    wired.git(&["commit", "-q", "--allow-empty", "-m", given], &env);
    let expected = format!("{given}\n{}Agent-Session: codex:{THREAD}\n", trailer());
    assert_eq!(message(wired.code()), expected.as_bytes());

    // A message that names one of them already gets the other.
    let given = format!("one\n\nagent-SESSION: codex:{THREAD}");
    wired.git(&["commit", "-q", "--allow-empty", "-m", &given], &env);
    let expected = format!("{given}\n{}", trailer());
    assert_eq!(message(wired.code()), expected.as_bytes());
    let given = format!("{given}\n{}", trailer());
    wired.git(&["commit", "-q", "--allow-empty", "-m", &given], &env);
    assert_eq!(message(wired.code()), given.as_bytes());
}

// REQ-LINK-005: an ephemeral Pi session has no file and leaves no trailer. Other markers still count.
#[test]
fn pi_names_only_a_persistent_session() {
    let wired = ready("sha1");
    let args = ["commit", "-q", "--allow-empty", "-m", "one"];
    let pi = ("PI_SESSION_ID", "project_1");
    wired.git(&args, &[pi, ("PI_CODING_AGENT", "true")]);
    assert_eq!(message(wired.code()), b"one\n");
    let env = [
        pi,
        ("PI_SESSION_FILE", "/private/custom.jsonl"),
        ("CODEX_THREAD_ID", THREAD),
    ];
    wired.git(&args, &env);
    let expected = format!("one\n\nAgent-Session: codex:{THREAD}\nAgent-Session: pi:project_1\n");
    assert_eq!(message(wired.code()), expected.as_bytes());
}

// REQ-LINK-005: the bytes that were given stay.
#[test]
fn a_message_of_any_bytes_keeps_them() {
    let wired = ready("sha1");
    let file = wired.fixture.dir.at("message");
    for (given, after) in [
        (&b"caf\xe9\n\nbody \xff\xfe\n"[..], "\n"),
        (b"one\r\n\r\nbody\r\n", "\r\n"),
        (b"# no comment\n\nbody", "\n\n"),
    ] {
        fs::write(&file, given).unwrap();
        let args = [
            "-c",
            "i18n.commitEncoding=latin1",
            "commit",
            "-q",
            "--allow-empty",
        ];
        let args = [&args[..], &["--cleanup=verbatim", "-F", &file]].concat();
        wired.git(&args, &AGENT);
        let trailer = match after {
            "\r\n" => trailer().replace('\n', "\r\n"),
            _ => trailer(),
        };
        let expected = [given, after.as_bytes(), trailer.as_bytes()].concat();
        assert_eq!(message(wired.code()), expected);
    }
}

// REQ-LINK-005, REQ-STORE-004: every other commit is byte for byte what it is without the hook. The commit IDs of the twins
// are compared.
#[test]
fn every_other_commit_is_what_it_is_without_the_hook() {
    let twins = Twins::new("sha1");
    let set = |value: &str| {
        for code in [twins.wired.code(), &twins.plain.code] {
            git(code, &["config", "register.trailer", value]);
        }
    };
    let commit = ["commit", "--allow-empty", "-m", "one"];
    twins.git(&commit, &AGENT);
    set("false");
    twins.git(&commit, &AGENT);
    set("true");
    twins.git(&commit, &[]);
    twins.git(&commit, &[AGENT[0]]);
    twins.git(&commit, &[AGENT[1]]);
    twins.git(
        &commit,
        &[AGENT[0], ("CLAUDE_CODE_SESSION_ID", "no valid ID")],
    );
    twins.git(&["commit", "--amend", "--allow-empty", "--no-edit"], &AGENT);
    twins.git(
        &["commit", "--amend", "--allow-empty", "-C", "HEAD~1"],
        &AGENT,
    );

    // With an editor, also one that changes nothing and also beside `-m`.
    let dir = twins.wired.fixture.dir.at("editor");
    write_program(&dir, "#!/bin/sh\nexit 0\n");
    let template = twins.wired.fixture.dir.at("template");
    fs::write(&template, "from a template\n").unwrap();
    for editor in ["true", &dir] {
        let env = [AGENT[0], AGENT[1], ("GIT_EDITOR", editor)];
        twins.git(&["commit", "--allow-empty", "-m", "one", "-e"], &env);
        twins.git(&["commit", "--allow-empty", "--amend"], &env);
    }

    // What Git makes itself.
    twins.git(&["reset", "-q", "--hard"], &[]);
    twins.git(&["checkout", "-q", "side"], &[]);
    for code in [twins.wired.code(), &twins.plain.code] {
        fs::write(format!("{code}/x"), "x").unwrap();
    }
    twins.git(&["add", "x"], &[]);
    twins.git(&["commit", "-m", "a person's"], &[]);
    twins.git(&["merge", "--no-ff", "main"], &AGENT);
    twins.git(&["merge", "--no-ff", "-m", "given", "main"], &AGENT);
    assert_eq!(twins.wired.log(), [""; 0]);
}

// REQ-LINK-005: "commits that are not the agent's get no trailer". When an agent picks, reverts or rebases the commit of a
// person, Git calls the hook exactly as for `git commit -m`.
#[test]
fn a_commit_that_git_makes_again_is_not_the_agents() {
    let twins = Twins::new("sha1");
    for code in [twins.wired.code(), &twins.plain.code] {
        git(code, &["config", "register.trailer", "true"]);
    }
    twins.git(&["reset", "-q", "--hard"], &[]);
    twins.git(&["checkout", "-q", "side"], &[]);
    for name in ["x", "y"] {
        for code in [twins.wired.code(), &twins.plain.code] {
            fs::write(format!("{code}/{name}"), name).unwrap();
        }
        twins.git(&["add", name], &[]);
        twins.git(&["commit", "-m", name], &[]);
    }
    twins.git(&["checkout", "-q", "main"], &[]);
    twins.git(&["cherry-pick", "side~1"], &AGENT);
    twins.git(&["revert", "--no-edit", "HEAD"], &AGENT);
    twins.git(&["checkout", "-q", "side"], &[]);
    twins.git(&["rebase", "main~2"], &AGENT);
    twins.git(&["rebase", "main"], &AGENT);
    // After them the agent's own commit has the trailer again.
    let args = ["commit", "-q", "--allow-empty", "-m", "one"];
    twins.wired.git(&args, &AGENT);
    let expected = format!("one\n\n{}", trailer());
    assert_eq!(message(twins.wired.code()), expected.as_bytes());
}

// REQ-LINK-005: a message without a text stays one that Git refuses.
#[test]
fn an_empty_message_still_stops_the_commit() {
    let wired = ready("sha1");
    let args = ["commit", "-q", "--allow-empty", "-m", ""];
    let mut command = super::command("git", wired.code(), &args, &AGENT);
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(wired.events(), []);
}

// REQ-LINK-005, REQ-STORE-004: a file that is a link or larger than one mebibyte is left alone.
#[test]
fn only_a_small_regular_file_is_changed() {
    let wired = ready("sha1");
    let code = wired.code();
    let env = [AGENT[0], AGENT[1], ("GIT_EDITOR", ":")];
    let prepare = |file: &str| {
        call(code, &["prepare-commit-msg", file, "message"], &env, b"");
    };
    let file = format!("{code}/.git/MESSAGE");
    let theirs = wired.fixture.dir.at("theirs");
    fs::write(&theirs, "one\n").unwrap();
    symlink(&theirs, &file).unwrap();
    prepare(".git/MESSAGE");
    assert!(fs::symlink_metadata(&file).unwrap().is_symlink());
    assert_eq!(fs::read(&theirs).unwrap(), b"one\n");
    fs::remove_file(&file).unwrap();

    for (bytes, is_changed) in [(1 << 20, true), ((1 << 20) + 1, false)] {
        fs::write(&file, vec![b'x'; bytes]).unwrap();
        // Absolute as in a linked worktree, or from the top.
        prepare(if is_changed { &file } else { ".git/MESSAGE" });
        let after = fs::read(&file).unwrap();
        assert_eq!(after.len() > bytes, is_changed, "{bytes}");
        assert_eq!(after.ends_with(trailer().as_bytes()), is_changed);
    }
    assert_eq!(wired.log(), [""; 0]);

    // A file that is not there, and a directory.
    prepare(".git/PLANTED");
    prepare(".git/refs");
    assert_eq!(wired.log(), ["hook-prepare-commit-msg io os=2"]);
    wired.assert_nowhere("PLANTED");
}

/// Whether a directory can get the set-group-ID bit here; makes one at this path to ask.
fn can_set_group_id(path: &str) -> bool {
    fs::create_dir(path).unwrap();
    match fs::set_permissions(path, fs::Permissions::from_mode(0o2770)) {
        Ok(()) => fs::metadata(path).unwrap().permissions().mode() & 0o2000 != 0,
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{error}");
            false
        }
    }
}

// REQ-LINK-005, REQ-STORE-004 (ARCHITECTURE section 5.2): in a shared repository Git writes the message for the group.
#[test]
fn the_message_file_keeps_its_mode() {
    let wired = ready("sha1");
    let code = wired.code();
    let file = format!("{code}/.git/COMMIT_EDITMSG");
    let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o7777;
    let env = [AGENT[0], AGENT[1], ("GIT_EDITOR", ":")];
    for given in [0o644, 0o664, 0o600] {
        fs::write(&file, "one\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(given)).unwrap();
        let args = ["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"];
        call(code, &args, &env, b"");
        let expected = format!("one\n\n{}", trailer());
        assert_eq!(fs::read(&file).unwrap(), expected.as_bytes());
        assert_eq!(mode(), given, "{given:o}");
    }

    // Through Git, with and without the trailer. Git gives the directories of a shared repository the set-group-ID bit,
    // and fails where the system refuses it (the sandbox of Nix).
    if !can_set_group_id(&wired.fixture.dir.at("shared")) {
        return;
    }
    git(code, &["config", "core.sharedRepository", "group"]);
    let args = ["commit", "-q", "--allow-empty", "-m", "one"];
    let mut modes = Vec::new();
    for env in [&AGENT[..], &[]] {
        fs::remove_file(&file).unwrap();
        wired.git(&args, env);
        modes.push(mode());
    }
    assert_eq!(modes[0], modes[1]);
}

/// Two repositories with `register.trailer` true, a commit "theirs" on `side` that changes `README` as `main` does too.
fn in_conflict() -> Twins {
    let twins = Twins::new("sha1");
    let codes = [twins.wired.code(), &twins.plain.code];
    for code in codes {
        git(code, &["config", "register.trailer", "true"]);
    }
    let write = |text: &str| {
        for code in codes {
            fs::write(format!("{code}/both"), text).unwrap();
        }
    };
    twins.git(&["reset", "-q", "--hard"], &[]);
    for (branch, text) in [("side", "theirs\n"), ("main", "ours\n")] {
        twins.git(&["checkout", "-q", branch], &[]);
        write(text);
        twins.git(&["add", "both"], &[]);
        twins.git(&["commit", "-m", text.trim_end()], &[]);
    }
    twins
}

// REQ-LINK-005 (ARCHITECTURE section 5.2): an agent that concludes a merge or a stopped pick, revert or rebase with a
// message of its own makes the commit that it makes without the hook.
#[test]
fn a_commit_that_concludes_what_stopped_gets_no_trailer() {
    for start in [
        &["merge", "side"][..],
        &["cherry-pick", "side"],
        &["revert", "--no-edit", "side"],
        &["rebase", "side"],
    ] {
        let twins = in_conflict();
        for code in [twins.wired.code(), &twins.plain.code] {
            let stopped = super::command("git", code, start, &AGENT).output().unwrap();
            assert_eq!(stopped.status.code(), Some(1), "{start:?}: {stopped:?}");
            fs::write(format!("{code}/both"), "both\n").unwrap();
        }
        twins.git(&["add", "both"], &[]);
        twins.git(&["commit", "-m", "concluded"], &AGENT);
        assert_eq!(message(twins.wired.code()), b"concluded\n", "{start:?}");
        assert_eq!(twins.wired.log(), [""; 0]);
    }
}
