//! The edits of a hook file.

use register_core::install::git::{
    Holds, Hook, Reason, Removal, add, holds, program as program_in, remove,
};
use register_core::install::{Change, Program};

use crate::program;
use crate::support::{Rng, check};

const BEGIN: &str = "# >>> gitregister >>>\n";
const END: &str = "# <<< gitregister <<<\n";
const OWN: &str = "# \"gitregister init\" wrote this file. \"gitregister uninstall\" deletes it, or only these lines if it has others.\n";
const ADDED: &str =
    "# \"gitregister init\" added these lines. \"gitregister uninstall\" removes them.\n";

fn written(file: Option<&[u8]>, hook: Hook, program: &Program) -> Vec<u8> {
    match add(file, hook, program) {
        Ok(Change::Write(new)) => new,
        other => panic!("{other:?}"),
    }
}

/// The lines between the note and the last marker.
fn statements(hook: Hook, program: &Program) -> String {
    let own = String::from_utf8(written(None, hook, program)).unwrap();
    let head = format!("#!/bin/sh\n{BEGIN}{OWN}");
    let statements = own.strip_prefix(&head).unwrap().strip_suffix(END).unwrap();
    statements.to_string()
}

// REQ-INST-001 REQ-INST-004
#[test]
fn a_new_file_has_only_the_lines_and_is_deleted_again() {
    for hook in Hook::ALL {
        let own = written(None, hook, &program());
        // The statements of the file are those of the line to add by hand, each on a line of its own.
        let lines = statements(hook, &program());
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines.join("; "), hook.by_hand(&program()));
        assert_eq!(
            lines.len(),
            if matches!(hook, Hook::PostRewrite | Hook::PrePush) {
                3
            } else {
                2
            }
        );

        assert_eq!(add(Some(&own), hook, &program()), Ok(Change::Unchanged));
        assert_eq!(remove(&own), Ok(Removal::Delete));
        assert_eq!(holds(Some(&own)), Holds::OnlyOurs);
        // The binary moved: the file is still one that only `init` wrote.
        let moved = written(Some(&own), hook, &Program::on_path());
        assert_eq!(moved, written(None, hook, &Program::on_path()));
        // Somebody took the first line away.
        let headless = own.strip_prefix(b"#!/bin/sh\n").unwrap();
        assert_eq!(remove(headless), Ok(Removal::Delete));
    }
}

// REQ-INST-001 REQ-INST-004
#[test]
fn the_lines_go_after_the_first_line_and_out_again() {
    for hook in Hook::ALL {
        let block = format!("{BEGIN}{ADDED}{}{END}", statements(hook, &program()));
        for rest in ["", "set -eu\necho \"$@\"\n", "exit 1", "\r\n\n"] {
            let file = format!("#!/bin/sh\n{rest}");
            let new = written(Some(file.as_bytes()), hook, &program());
            assert_eq!(new, format!("#!/bin/sh\n{block}{rest}").into_bytes());
            assert_eq!(remove(&new), Ok(Removal::Write(file.clone().into_bytes())));
            assert_eq!(add(Some(&new), hook, &program()), Ok(Change::Unchanged));
            assert_eq!(holds(Some(&new)), Holds::Other);
            assert_eq!(holds(Some(file.as_bytes())), Holds::Other);
            assert_eq!(remove(file.as_bytes()), Ok(Removal::Unchanged));
        }
    }
    assert_eq!(holds(None), Holds::Nothing);
}

// REQ-INST-003: the program of a file whose lines are as this version writes them, whatever is around them.
#[test]
fn a_file_tells_the_program_of_its_lines() {
    for hook in Hook::ALL {
        for program in [program(), Program::on_path()] {
            let theirs: &[u8] = b"#!/bin/sh\necho done\n";
            for file in [None, Some(theirs)] {
                let new = written(file, hook, &program);
                assert_eq!(program_in(&new, hook), Some(program.clone()));
                let with_bytes = [new.as_slice(), b"\xff\n"].concat();
                assert_eq!(program_in(&with_bytes, hook), Some(program.clone()));
                // Changed by hand, and with one marker.
                let text = String::from_utf8(new).unwrap();
                let changed = text.replace("hook p", "hook  p");
                assert_eq!(program_in(changed.as_bytes(), hook), None);
                assert_eq!(program_in(text.replace(END, "").as_bytes(), hook), None);
            }
            assert_eq!(program_in(theirs, hook), None);
            assert_eq!(program_in(b"", hook), None);
        }
    }
    let other = written(None, Hook::PrePush, &program());
    assert_eq!(program_in(&other, Hook::PostCommit), None);
}

// REQ-INST-004
#[test]
fn what_the_user_wrote_around_the_lines_stays() {
    let hook = Hook::PrePush;
    let own = String::from_utf8(written(None, hook, &program())).unwrap();
    let edited = own.replace(BEGIN, &format!("echo before\n{BEGIN}")) + "echo after\n";
    let left = b"#!/bin/sh\necho before\necho after\n".to_vec();
    assert_eq!(remove(edited.as_bytes()), Ok(Removal::Write(left)));
    assert_eq!(holds(Some(edited.as_bytes())), Holds::Other);

    // What stands between the markers is replaced, whatever it is; the lines of the user around them are not.
    let old = format!("#!/bin/bash\necho before\n  {BEGIN}an older version\n{END}echo after");
    let new = written(Some(old.as_bytes()), hook, &program());
    let lines = statements(hook, &program());
    let expected = format!("#!/bin/bash\necho before\n  {BEGIN}{ADDED}{lines}{END}echo after");
    assert_eq!(new, expected.into_bytes());
    let left = b"#!/bin/bash\necho before\necho after".to_vec();
    assert_eq!(remove(&new), Ok(Removal::Write(left)));

    // An editor took the last line feed away.
    let cut = own.strip_suffix('\n').unwrap();
    assert_eq!(remove(cut.as_bytes()), Ok(Removal::Delete));
    assert_eq!(
        add(Some(cut.as_bytes()), hook, &program()),
        Ok(Change::Unchanged)
    );
}

// REQ-INST-001
#[test]
fn only_a_script_of_a_known_shell_is_changed() {
    let shells = [
        "#!/bin/sh",
        "#! /bin/sh",
        "#!\t/usr/local/bin/bash -eu",
        "#!/bin/dash ",
        "#!/bin/zsh -f",
        "#!/bin/ksh",
        "#!sh",
        "#!/usr/bin/env sh",
        "#!/usr/bin/env  zsh -e",
        "#!/usr/bin/env -S bash -eu",
        "#!/usr/bin/env /opt/bin/bash",
    ];
    for first in shells {
        let file = format!("{first}\necho \n");
        written(Some(file.as_bytes()), Hook::PostCommit, &program());
        let refused = add(Some(first.as_bytes()), Hook::PostCommit, &program());
        assert_eq!(refused, Err(Reason::NoLineEnd), "{first}");
    }
    let others = [
        "",
        "\n",
        "echo no first line",
        " #!/bin/sh",
        "\u{feff}#!/bin/sh",
        "#/bin/sh",
        "#!",
        "#!/bin/sh/",
        "#!/bin/fish",
        "#!/bin/shell",
        "#!/bin/rbash",
        "#!/usr/bin/python3 sh",
        "#!/usr/bin/env",
        "#!/usr/bin/env -S",
        "#!/usr/bin/env python3",
        "#!/usr/bin/env -i sh",
        "#!/usr/bin/env A=b sh",
        "#!/bin/sh\r",
        "#!/bin/sh -e\r",
        "\u{7f}ELF",
    ];
    for first in others {
        for file in [first.to_string(), format!("{first}\nexit 0\n")] {
            let refused = add(Some(file.as_bytes()), Hook::PostCommit, &program());
            assert_eq!(refused, Err(Reason::NotAShellScript), "{file:?}");
            assert_eq!(holds(Some(file.as_bytes())), Holds::Other);
            assert_eq!(remove(file.as_bytes()), Ok(Removal::Unchanged));
        }
    }
}

// REQ-INST-001 REQ-INST-004
#[test]
fn damaged_markers_stop_both_directions() {
    let damaged = [
        BEGIN.to_string(),
        END.to_string(),
        format!("{END}{BEGIN}"),
        format!("{BEGIN}{BEGIN}{END}"),
        format!("{BEGIN}{END}{END}"),
        format!("{BEGIN}{END}{BEGIN}{END}"),
        format!("\t{BEGIN}echo\n"),
    ];
    for lines in damaged {
        let file = format!("#!/bin/sh\n{lines}");
        let file = file.as_bytes();
        let refused = add(Some(file), Hook::PrePush, &program());
        assert_eq!(refused, Err(Reason::MarkersDamaged), "{lines}");
        assert_eq!(remove(file), Err(Reason::MarkersDamaged), "{lines}");
        assert_eq!(holds(Some(file)), Holds::Other);
    }
    // A line that only mentions a marker is none.
    let file = format!("#!/bin/sh\necho '# >>> gitregister >>>'\n# {END}");
    assert_eq!(remove(file.as_bytes()), Ok(Removal::Unchanged));
}

#[test]
fn a_reason_says_what_to_do() {
    let text = Reason::NotAShellScript.to_string();
    assert!(text.contains("by hand"));
    assert!(Reason::NoLineEnd.to_string().contains("add one"));
    let text = Reason::MarkersDamaged.to_string();
    assert!(text.contains(BEGIN.trim()) && text.contains(END.trim()));
}

/// A script with a first line that `add` takes, and lines that are not text or look like ours.
fn script(rng: &mut Rng, size: usize) -> Vec<u8> {
    let firsts: [&[u8]; 4] = [
        b"#!/bin/sh\n",
        b"#!/usr/bin/env bash\n",
        b"#! /bin/zsh -\xff\n",
        b"#!/bin/ksh\n",
    ];
    let lines: [&[u8]; 9] = [
        b"\n",
        b"set -eu\n",
        b"\xff\xfe\0\r\n",
        b"# >>> gitregister >>> \xe9\n",
        b"echo '# <<< gitregister <<<'\n",
        b"#!/bin/sh\n",
        ADDED.as_bytes(),
        OWN.as_bytes(),
        b"no line end ",
    ];
    let mut script = rng.pick(&firsts).to_vec();
    for _ in 0..rng.below(size) {
        script.extend_from_slice(rng.pick(&lines));
    }
    script
}

// REQ-INST-001 REQ-INST-004
#[test]
fn adding_changes_no_other_byte_and_removing_gives_the_file_back() {
    check(4000, 12, script, |file| {
        Hook::ALL.into_iter().all(|hook| {
            let new = written(Some(file), hook, &program());
            let first = file.iter().position(|byte| *byte == b'\n').unwrap() + 1;
            let is_inserted = new.starts_with(&file[..first])
                && new.ends_with(&file[first..])
                && new[first..].starts_with(BEGIN.as_bytes());
            let moved = written(Some(&new), hook, &Program::on_path());
            let back = Ok(Removal::Write(file.clone()));
            is_inserted
                && add(Some(&new), hook, &program()) == Ok(Change::Unchanged)
                && moved == written(Some(file), hook, &Program::on_path())
                && remove(&new) == back
                && remove(&moved) == back
        })
    });
}

// REQ-INST-001, REQ-INST-004. A version that ignored pre-push input is still ours.
#[test]
fn an_old_pre_push_file_is_recognized_and_updated_in_place() {
    let hook = Hook::PrePush;
    let program = program();
    let old = statements(Hook::PostCommit, &program).replace("post-commit", "pre-push");
    for (note, tail) in [(OWN, ""), (ADDED, "cat >received\nexit 9\n")] {
        let prior = format!("#!/bin/sh\n{BEGIN}{note}{old}{END}{tail}");
        let file = prior.as_bytes();
        assert_eq!(program_in(file, hook), Some(program.clone()));
        let updated = written(Some(file), hook, &program);
        assert_eq!(remove(&updated), remove(file));
        assert_eq!(add(Some(&updated), hook, &program), Ok(Change::Unchanged));
    }
}
