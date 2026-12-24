//! Which scripts call the program without the lines of `init`.

use register_core::install::Program;
use register_core::install::git::{Hook, calls};

use crate::support::Rng;

// REQ-INST-001, REQ-INST-003: the line that `init` prints counts wherever it is put, also when the path has what looks
// like a comment.
#[test]
fn the_line_to_add_by_hand_is_a_call() {
    let programs = ["/opt/gitregister", "/a #b/it's #c/gitregister", "/x/y"];
    let programs = programs.map(|path| Program::at(path).unwrap());
    for program in programs.iter().chain([&Program::on_path()]) {
        for hook in Hook::ALL {
            let line = hook.by_hand(program);
            let escaped = line.replace('\\', "\\\\").replace('"', "\\\"");
            for file in [
                line.clone(),
                format!("#!/bin/sh\nset -eu\n\t{line}\nexit 0\n"),
                format!("#!/usr/bin/env python3\nimport os\nos.system(\"{escaped}\")\n"),
            ] {
                assert!(calls(file.as_bytes(), hook), "{file}");
                for other in Hook::ALL.into_iter().filter(|other| *other != hook) {
                    assert!(!calls(file.as_bytes(), other), "{file}");
                }
            }
            let comment = format!("#!/bin/sh\n# {line}\n");
            assert!(!calls(comment.as_bytes(), hook), "{comment}");
        }
    }
}

// REQ-INST-001, REQ-INST-003: a call is a command, in whatever language, and not two words somewhere in the file.
#[test]
fn a_call_is_told_from_a_mention() {
    let calling = [
        "gitregister hook post-commit",
        "  gitregister hook post-commit \"$@\" || true",
        "gitregister hook post-commit # for the team",
        "exec /usr/local/bin/gitregister hook post-commit \"$@\"",
        "\"$HOME/a dir/gitregister\" hook post-commit",
        "git register hook post-commit \"$@\"",
        "git-register hook post-commit",
        "case $x in *) gitregister hook post-commit;; esac",
        "bin=/opt/gitregister\n\"$bin\" hook post-commit",
        "bin=/opt/gitregister; ${bin} hook post-commit",
        "subprocess.run([\"gitregister\", \"hook\", \"post-commit\"])",
        "execFileSync('gitregister', ['hook', 'post-commit'])",
        "echo \"a # b\" && gitregister hook post-commit",
        "echo it\\'s && gitregister hook post-commit # it's",
        "echo a#b && gitregister hook post-commit",
        "x=\u{e9}\u{1f600} gitregister hook post-commit\r",
    ];
    let mentioning = [
        "",
        "#!/bin/sh\n# TODO: gitregister hook post-commit\nexit 0\n",
        "exit 0 # gitregister hook post-commit",
        "exit 0;# gitregister hook post-commit",
        "echo 'a' \"b\" # gitregister hook post-commit",
        "\t// gitregister hook post-commit",
        "-- gitregister hook post-commit",
        "#gitregister hook post-commit",
        "gitregister status # the hook post-commit",
        "gitregister status\nother hook post-commit",
        "gitregister\nhook post-commit",
        "gitregister hook post-commits",
        "gitregister hook post-rewrite",
        "gitregister hooks post-commit",
        "my-gitregister hook post-commit",
        "register hook post-commit",
        "git log; register hook post-commit",
        "\"$bin\" hook post-commit",
        "# gitregister\n\"$bin\" hook post-commit",
    ];
    for script in calling {
        assert!(calls(script.as_bytes(), Hook::PostCommit), "{script}");
    }
    for script in mentioning {
        assert!(!calls(script.as_bytes(), Hook::PostCommit), "{script}");
    }
    let odd = b"\xff\xfe\ngitregister hook post-commit \xff\n";
    assert!(calls(odd, Hook::PostCommit), "bytes that are no text");
}

/// What a shell runs. Each is put into a script behind its first line.
const RUN: &[&str] = &[
    "exec gitregister hook post-commit",
    "sh -c 'gitregister hook post-commit'",
    "FOO=1 /usr/local/bin/gitregister hook post-commit",
    "if gitregister hook post-commit; then :; fi",
    "echo done; gitregister hook post-commit",
    "echo done && gitregister hook post-commit",
    "echo done || gitregister hook post-commit",
    "echo done | gitregister hook post-commit",
    "echo done & gitregister hook post-commit",
    "echo done\ngitregister hook post-commit",
    "echo done;gitregister hook post-commit",
    "{ echo done; gitregister hook post-commit; }",
    "(echo done; gitregister hook post-commit)",
    "(echo done) && gitregister hook post-commit",
    "case $x in a) echo a;; *) gitregister hook post-commit;; esac",
    // The output of a command is printed, and the command runs.
    "echo \"$(gitregister hook post-commit)\"",
    "echo $(true; gitregister hook post-commit) x",
    "echo `gitregister hook post-commit`",
    "echo \"a `gitregister hook post-commit` b\"",
    "echo $(\n  gitregister hook post-commit\n)",
    "cat <(gitregister hook post-commit)",
    // What ends the words of `echo`, and what does not.
    "echo it\\'s; gitregister hook post-commit",
    "echo \"a \\\" b\"; gitregister hook post-commit",
    "echo 'a\\'; gitregister hook post-commit",
    "echo \"it's\"; gitregister hook post-commit",
    "echo \"$(echo x)\"; gitregister hook post-commit",
    "echo a >&2; gitregister hook post-commit",
    "echo a >b & gitregister hook post-commit",
    "echo # done\ngitregister hook post-commit",
    "echo a\\\n b; gitregister hook post-commit",
    "echo a#b; gitregister hook post-commit",
    "echo $((1 + (2))); gitregister hook post-commit",
    "echo `true`; gitregister hook post-commit",
    // No `echo`, whatever stands beside it.
    "myecho gitregister hook post-commit",
    "echo=1 gitregister hook post-commit",
    "run echo; gitregister hook post-commit",
    "tool gitregister hook post-commit",
    "\"$(dirname \"$0\")/gitregister\" hook post-commit",
    "\"$(echo /opt)/gitregister\" hook post-commit",
    "gitregister hook \\\n  post-commit",
    // A quote that is open at the end of a line, as in a document that the script holds, goes on only where it is printed.
    "cat <<END\nit's\nEND\n# or\ngitregister hook post-commit",
    "bin=$(echo /opt/gitregister)\n\"$bin\" hook post-commit",
    "x='\ngitregister hook post-commit'",
    // Beside and behind a document, and where `<<` begins none.
    "cat <<END; gitregister hook post-commit\ntext\nEND",
    "cat <<END &&\ntext\nEND\ngitregister hook post-commit",
    "cat <<END\ntext\nEND\ngitregister hook post-commit",
    "cat <<END\nEND\ngitregister hook post-commit",
    "cat <<-END\n\ttext\n\tEND\ngitregister hook post-commit",
    "cat <<END;x=1\nEND\ngitregister hook post-commit",
    "cat <<A <<B\nB\nA\nB\ngitregister hook post-commit",
    "cat <<\"END\" # it's\ntext\nEND\ngitregister hook post-commit",
    "cat <<<END\ngitregister hook post-commit",
    "cat <\ngitregister hook post-commit",
    "cat <<\ngitregister hook post-commit",
    "echo '<<END'\ngitregister hook post-commit",
    "echo \\<<END\ngitregister hook post-commit",
    "echo # <<END\ngitregister hook post-commit",
    "x=$((1<<2))\ngitregister hook post-commit",
    "x=$(( (1) << (2) << 3 ))\ngitregister hook post-commit",
    "((x = 1 << 2))\ngitregister hook post-commit",
];

/// What a shell only prints.
const PRINTED: &[&str] = &[
    "echo gitregister hook post-commit",
    "printf '%s\\n' \"gitregister hook post-commit\"",
    "true && echo \"run: gitregister hook post-commit\"",
    "true || echo gitregister hook post-commit",
    "true | echo gitregister hook post-commit",
    "true & echo gitregister hook post-commit",
    "true; echo gitregister hook post-commit",
    "true;echo gitregister hook post-commit",
    "(echo gitregister hook post-commit)",
    "( echo gitregister hook post-commit )",
    "{ echo gitregister hook post-commit; }",
    "say() { echo gitregister hook post-commit; }",
    "function say { echo gitregister hook post-commit; }",
    "if true; then echo gitregister hook post-commit; else printf gitregister hook post-commit; fi",
    "if ! true; then echo a; elif true; then echo gitregister hook post-commit; fi",
    "for a in b; do echo gitregister hook post-commit; done",
    "while ! echo gitregister hook post-commit; do true; done",
    "case $x in a) echo gitregister hook post-commit;; esac",
    "x=$(echo gitregister hook post-commit)",
    "x=`echo gitregister hook post-commit`",
    "\techo gitregister hook post-commit",
    "/bin/echo gitregister hook post-commit",
    "/usr/bin/printf gitregister hook post-commit",
    "\"echo\" gitregister hook post-commit",
    "command echo gitregister hook post-commit",
    "exec echo gitregister hook post-commit",
    "FOO=1 BAR='a b' echo gitregister hook post-commit",
    // Nothing in quotes begins a command.
    "echo 'a; gitregister hook post-commit'",
    "echo \"a && gitregister hook post-commit\"",
    "echo \"a \\\" ; gitregister hook post-commit\"",
    "echo a\\; gitregister hook post-commit",
    "echo \"$(true) gitregister hook post-commit\"",
    "echo \"$(true \"a)\") gitregister hook post-commit\"",
    // The parts of a redirection are none of a command.
    "echo >&2 gitregister hook post-commit",
    ">&2 echo gitregister hook post-commit",
    ">&2 2> /dev/null echo gitregister hook post-commit",
    "echo a &>b gitregister hook post-commit",
    "echo a >|b gitregister hook post-commit",
    // Over several lines.
    "echo \"run\n  gitregister hook post-commit\n# gitregister hook post-commit\n\"",
    "printf '%s\\n' \\\n  'gitregister hook post-commit'",
    "echo a # gitregister hook post-commit",
    "cat <<END\nit's\nEND\n# gitregister hook post-commit",
    // A backslash takes the meaning away.
    "\\echo gitregister hook post-commit",
    "echo \"\\$(gitregister hook post-commit)\"",
    "echo \"a \\`gitregister hook post-commit\\`\"",
    // What was printed in between is over.
    "echo `true` gitregister hook post-commit",
    "echo \"(gitregister hook post-commit)\"",
    "MY_NAME1=x echo gitregister hook post-commit",
    // A document that the script holds is text.
    "cat <<END\n  gitregister hook post-commit\nEND",
    "cat << END\ngitregister hook post-commit\nEND",
    "cat <<'END'\ngitregister hook post-commit\nEND",
    "cat << \"THE END\"\ngitregister hook post-commit\nTHE END",
    "cat <<\\END\ngitregister hook post-commit\nEND",
    "cat <<E'N'D\ngitregister hook post-commit\nEND",
    "cat <<''\ngitregister hook post-commit\n",
    "cat <<-END\n\tgitregister hook post-commit\n\t\tEND",
    "cat <<- END\ngitregister hook post-commit\nEND",
    "cat <<END >&2\ngitregister hook post-commit\nEND",
    "cat >&2 <<END\ngitregister hook post-commit\nEND",
    "cat <<END|sed s/a/b/\ngitregister hook post-commit\nEND",
    "cat <<END \\\n  >&2\ngitregister hook post-commit\nEND",
    "cat <<\\\nEND\ngitregister hook post-commit\nEND",
    "cat <<END # help\ngitregister hook post-commit\nEND",
    "cat <<A <<-B\nB\ngitregister hook post-commit\nA\ngitregister hook post-commit\n\tB",
    "if true; then cat <<END; fi\ngitregister hook post-commit\nEND",
    "(cat <<END)\ngitregister hook post-commit\nEND",
    "echo \"$(cat <<END\ngitregister hook post-commit\nEND\n)\"",
    // Only the whole line ends it, and only `<<-` passes over tabs.
    "cat <<END\n END\nEND \nENDS\n\tEND\ngitregister hook post-commit\nEND",
    "cat <<-END\n  END\ngitregister hook post-commit\nEND",
    // Nothing in it means anything.
    "cat <<END\nit's \"a\" `b $(c <<X \\\ngitregister hook post-commit\nEND",
    "cat <<END\n$(gitregister hook post-commit)\nEND",
    // Two lines are two commands.
    "gitregister\nhook post-commit",
];

// REQ-INST-001, REQ-INST-003: a hook that only prints the words calls nothing. Only a shell script is read that closely.
#[test]
fn what_a_shell_prints_is_no_call() {
    let shells = ["#!/bin/sh", "#!/usr/bin/env bash", "#!/usr/bin/env -S zsh"];
    for first in shells {
        for (lines, is_call) in [(PRINTED, false), (RUN, true)] {
            for line in lines {
                let script = format!("{first}\n{line}\n");
                let found = calls(script.as_bytes(), Hook::PostCommit);
                assert_eq!(found, is_call, "{script}");
                // What a line was has no effect on the ones after it.
                let script = format!("{script}gitregister hook pre-push\necho x\n");
                assert!(calls(script.as_bytes(), Hook::PrePush), "{script}");
                let found = calls(script.as_bytes(), Hook::PostCommit);
                assert_eq!(found, is_call, "{script}");
            }
        }
    }
    // Without its end a document goes on to the end of the script.
    assert!(!calls(
        b"#!/bin/sh\ncat <<END\ngitregister hook post-commit\n",
        Hook::PostCommit
    ));
    for first in ["#!/usr/bin/env python3", "#!/usr/bin/perl", ""] {
        let script = format!("{first}\necho gitregister hook post-commit\n");
        assert!(calls(script.as_bytes(), Hook::PostCommit), "{script}");
    }
}

// REQ-INST-001, REQ-VER-001: a call on a line of its own is found behind anything that leaves nothing open, and an `echo` in
// front of plain words makes a call of nothing.
#[test]
fn any_shell_script_has_an_answer() {
    let parts = [
        "echo",
        "printf",
        "gitregister hook post-commit",
        "gitregister",
        "hook",
        "post-commit",
        "x=1",
        "if",
        "{",
        "}",
        " ",
        " ",
        " ",
        "\n",
        ";",
        "&",
        "|",
        "(",
        ")",
        "$",
        "`",
        "<",
        ">",
        "#",
        "'",
        "\"",
        "\\",
        "\u{e9}",
        "\r",
    ];
    let mut rng = Rng::new(0x36d0_f00d);
    for _ in 0..20_000 {
        let count = rng.below(24);
        let text: String = (0..count).map(|_| *rng.pick(&parts)).collect();
        let script = format!("#!/bin/sh\n{text}\n");
        let found = calls(script.as_bytes(), Hook::PostCommit);
        if !text.contains("gitregister") {
            assert!(!found, "{script}");
        }
        if !text.contains(['\'', '"', '\\', '`', '(']) && !text.contains("<<") {
            let script = format!("{script}gitregister hook post-commit\n");
            assert!(calls(script.as_bytes(), Hook::PostCommit), "{script}");
        }
        // Whatever a document holds, it is text, and what comes after it is not.
        let script = format!("#!/bin/sh\ncat <<'END'\n{text}\nEND\n");
        assert!(!calls(script.as_bytes(), Hook::PostCommit), "{script}");
        let script = format!("{script}gitregister hook post-commit\n");
        assert!(calls(script.as_bytes(), Hook::PostCommit), "{script}");
        let words = text.replace(['\n', ';', '&', '|', '(', ')', '`', '\'', '"', '\\'], "");
        let script = format!("#!/bin/sh\necho {words}\n");
        assert!(!calls(script.as_bytes(), Hook::PostCommit), "{script}");
    }
}

// REQ-VER-001: any bytes have an answer, and a comment in front of every line leaves no call.
#[test]
fn any_file_has_an_answer() {
    let parts = [
        "gitregister",
        "hook",
        "post-commit",
        " ",
        "\n",
        "#",
        "'",
        "\"",
        "\\",
        "$",
        "/",
        ";",
        "\u{e9}",
        "//",
        "--",
    ];
    let mut rng = Rng::new(0x36c0_f00d);
    for _ in 0..5_000 {
        let count = rng.below(14);
        let text: String = (0..count).map(|_| *rng.pick(&parts)).collect();
        calls(text.as_bytes(), Hook::PostCommit);
        let commented: String = text.lines().map(|line| format!("# {line}\n")).collect();
        assert!(
            !calls(commented.as_bytes(), Hook::PostCommit),
            "{commented}"
        );
    }
}
