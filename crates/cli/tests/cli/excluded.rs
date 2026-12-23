//! `register.exclude`: which sessions `import` leaves out, compared with what Git finds for the same pathspecs.

use std::fs;

use register_core::capture::Exclude;

use crate::import::{EXAMPLE, word};
use crate::{Fixture, git, write};

// REQ-PRIV-004: a session that changed an excluded file is not captured, however its transcript names the file.
#[test]
fn a_session_that_changed_an_excluded_file_is_left_out() {
    let fixture = Fixture::with_store("sha1");
    let inside = EXAMPLE.replace("/work/project", &fixture.code);
    fixture.configure("register.exclude", "private");
    assert_eq!(word(&fixture.imported(&inside)), "captured");
    let refs = fixture.refs();
    fixture.configure("register.exclude", "src/*.rs");
    let state = fs::read(fixture.state_file()).unwrap();
    let relative = inside.replace(&format!("\"{}/src/a.rs\"", fixture.code), "\"src/a.rs\"");
    assert_ne!(relative, inside);
    // The call has no directory of its own, so the name starts at the one of the header.
    let below = relative
        .replacen(&fixture.code, &format!("{}/src", fixture.code), 1)
        .replace("\"src/a.rs\"]", "\"a.rs\"]");
    for content in [&inside, &relative, &below, &(inside.clone() + "more\n")] {
        assert_eq!(
            fixture.imported(content),
            "excluded: not captured  my-agent:run_42\n  The session changed a file that register.exclude names. Nothing new is recorded.\n"
        );
    }
    assert_eq!(fixture.refs(), refs);
    assert_eq!(fs::read(fixture.state_file()).unwrap(), state);
    // Only changed files count, and not what else a transcript names.
    let read_only = inside.replace("\"files\"", "\"seen\"");
    assert_eq!(word(&fixture.imported(&read_only)), "captured");
}

// REQ-PRIV-004: Git and `Exclude` agree on every pathspec here and every file.
#[test]
fn pathspecs_match_as_those_of_git() {
    let fixture = Fixture::new("sha1");
    let files = [
        "a",
        "ab",
        "a.b",
        "src/a.rs",
        "src/b/a.rs",
        "src/b/c.txt",
        "srcs/a",
        "sec ret/k.pem",
        "x/src/a.rs",
        "d/a.b/c",
    ];
    for file in files {
        write(&format!("{}/{file}", fixture.code), b"x");
    }
    git(&fixture.code, &["add", "--all"]);
    let worktrees = [fixture.code.clone()];
    for spec in [
        ".",
        "a",
        "a?",
        "a*",
        "*a",
        "*",
        "src",
        "src/",
        "src/b",
        "./src//b",
        "src/*",
        "src/*.rs",
        "*.rs",
        "*/a.rs",
        "s*/a*",
        "src?a.rs",
        "*.pem",
        "sec ret",
        "sec*t/",
        "a.b",
        "a.b/",
        "*b/c",
        "d/a.b/c",
        "d/*/c",
        "nothing",
        "src/.",
        "src/b/a.rs/",
        "s?c",
        "s?c/",
        "src*",
        "src**rs",
        "?",
        "??",
    ] {
        let listed = git(&fixture.code, &["ls-files", "-z", "--", spec]);
        let exclude = Exclude::new(&[spec.to_string()]).unwrap();
        let all = git(&fixture.code, &["ls-files", "-z"]);
        let mine = all
            .split_terminator('\0')
            .filter(|file| exclude.matches(&format!("{}/{file}", fixture.code), None, &worktrees));
        let theirs: Vec<&str> = listed.split_terminator('\0').collect();
        assert_eq!(mine.collect::<Vec<_>>(), theirs, "{spec}");
    }
}
