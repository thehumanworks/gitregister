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
