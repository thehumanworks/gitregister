//! Which edits and calls are in the worktree of the commit.

use register_core::link::{Call, Edit};

use crate::case::{CLAUDE, Case, HERE, call, edit, words};

const ONE: &str = "claude-code:one";
const NOWHERE: &str = "NoCall NoMarker OtherWorktree";
const OTHER_FILES: &str = "NoCall NoMarker OtherFiles";

// REQ-LINK-007, REQ-LINK-008: an edit counts by its absolute path, compared by components.
#[test]
fn an_edit_counts_when_its_path_is_a_changed_path_of_this_worktree() {
    let cases = [
        ("/work/project/src/a.rs", "assisted files:1"),
        ("//work/./project//src/./a.rs", "assisted files:1"),
        // The same relative path in another worktree, one of which has a name that starts with the name of this one.
        ("/work/project2/src/a.rs", NOWHERE),
        ("/work/side/src/a.rs", NOWHERE),
        ("/work/src/a.rs", NOWHERE),
        ("/src/a.rs", NOWHERE),
        // It does not say where.
        ("src/a.rs", NOWHERE),
        ("", NOWHERE),
        ("work/project/src/a.rs", NOWHERE),
        // A link can make this another file.
        ("/work/project/lib/../src/a.rs", NOWHERE),
        ("/work/side/../project/src/a.rs", NOWHERE),
        // Here, and not a file of the commit.
        ("/work/project/src/b.rs", OTHER_FILES),
        ("/work/project/a.rs", OTHER_FILES),
        ("/work/project/src/a.rs/x", OTHER_FILES),
        ("/work/project/src", OTHER_FILES),
        ("/work/project/x/src/a.rs", OTHER_FILES),
        ("/work/project/SRC/a.rs", OTHER_FILES),
        ("/work/project", OTHER_FILES),
        ("/work/project/src/..a.rs", OTHER_FILES),
    ];
    for (path, expected) in cases {
        let case = Case::new().session(ONE, &[edit(90, path)], &[]);
        assert_eq!(case.of(ONE), expected, "{path}");
    }
}

// REQ-LINK-007, REQ-LINK-008
#[test]
fn a_call_counts_when_it_ran_in_this_worktree() {
    let here = "agent tool-commit";
    let elsewhere = "OtherWorktree NoMarker NoEdit";
    let cases = [
        (Some("/work/project"), here),
        (Some("/work/project/"), here),
        (Some("/work/project/src/deep"), here),
        (Some("/work/project2"), elsewhere),
        (Some("/work"), elsewhere),
        (Some("/"), elsewhere),
        (Some("project"), elsewhere),
        (Some("/work/project/.."), elsewhere),
        (Some("/work/project/src/.."), elsewhere),
        (Some(""), elsewhere),
        // A call without a directory counts for no worktree.
        (None, elsewhere),
    ];
    for (cwd, expected) in cases {
        let call = Call {
            cwd,
            ..call(90, 110, "git commit")
        };
        let case = Case::new().session(ONE, &[], &[call]);
        assert_eq!(case.of(ONE), expected, "{cwd:?}");
    }
}

// REQ-LINK-007: a worktree inside this one is another worktree.
#[test]
fn a_path_belongs_to_the_innermost_worktree() {
    let side = "/work/project/trees/side";
    let cases: &[(&[&str], &str, bool)] = &[
        (&[], side, true),
        (&[side], side, false),
        (
            &["/work/project/trees/side/"],
            "/work/project/trees/side/src",
            false,
        ),
        (&[side], "/work/project/trees/side2", true),
        (&[side], "/work/project/trees", true),
        // Those around this one, beside it, or equal to it take nothing away.
        (
            &["/work", "/", "/work/side", "/work/side/project/src", HERE],
            "/work/project/src",
            true,
        ),
        // Those that say nothing neither.
        (
            &["trees/side", "", "/work/project/x/.."],
            "/work/project/x",
            true,
        ),
    ];
    for (others, directory, is_here) in cases {
        let call = Call {
            cwd: Some(directory),
            ..call(90, 110, "git commit")
        };
        let mut case = Case::new().session(ONE, &[], &[call]);
        case.commit.others = others.to_vec();
        let expected = match is_here {
            true => "agent tool-commit",
            false => "OtherWorktree NoMarker NoEdit",
        };
        assert_eq!(case.of(ONE), expected, "{others:?} {directory}");
    }
}

// REQ-LINK-007: an edit in a worktree inside this one is not one of this worktree either, for no kind of evidence.
#[test]
fn an_edit_in_a_worktree_inside_this_one_is_not_here() {
    let path = "/work/project/trees/side/src/a.rs";
    let mut case = Case::new()
        .marker(CLAUDE)
        .session(ONE, &[edit(100, path)], &[]);
    case.commit.changed = [("trees/side/src/a.rs".as_bytes(), None)].into();
    assert_eq!(case.of(ONE), "agent env:claude-code files:1");
    case.commit.others = vec!["/work/project/trees/side"];
    assert_eq!(case.of(ONE), "NoCall NotWorking OtherWorktree");
}

// REQ-LINK-007: a worktree whose path says nothing has no sessions.
#[test]
fn the_path_of_the_worktree_is_normal_and_absolute() {
    let cases = [
        ("/work/project/", true),
        ("//work//./project", true),
        ("/", false),
        ("", false),
        ("work/project", false),
        ("/work/side/../project", false),
    ];
    for (worktree, is_here) in cases {
        let edits = [edit(90, "/work/project/src/a.rs")];
        let mut case = Case::new().session(ONE, &edits, &[]);
        case.commit.worktree = worktree;
        assert_eq!(case.of(ONE).starts_with("assisted"), is_here, "{worktree}");
    }
    // Everything is in the worktree `/`.
    let mut case = Case::new().session(ONE, &[edit(90, "/src/a.rs")], &[]);
    case.commit.worktree = "/";
    assert_eq!(case.of(ONE), "assisted files:1");
}

// REQ-LINK-007: Git's paths are bytes, and those of a transcript are text.
#[test]
fn a_changed_path_that_is_not_utf_8_is_no_edited_file() {
    let edits = [
        edit(90, "/work/project/caf\u{fffd}"),
        edit(90, "/work/project/caf\u{e9}"),
    ];
    let mut case = Case::new().session(ONE, &edits, &[]);
    case.commit.changed = [(&b"caf\xe9"[..], None)].into();
    assert_eq!(case.of(ONE), OTHER_FILES);
    case.commit.changed = [("caf\u{e9}".as_bytes(), None)].into();
    assert_eq!(case.of(ONE), "assisted files:1");
}

// REQ-NFR-006: what a transcript says is not in the debug text, which can end up in a message.
#[test]
fn debug_text_shows_no_content() {
    let edit = Edit {
        at: None,
        path: "/secret",
    };
    assert_eq!(format!("{edit:?}"), "Edit { at: None, path: 7 }");
    let call = Call {
        cwd: Some(HERE),
        command: Some("git"),
        output: Some(words("5ec2e75ec2e7 5ec2e7a")),
        ..Call::default()
    };
    assert_eq!(
        format!("{call:?}"),
        "Call { start: None, end: None, cwd: Some(13), command: Some(3), output: Some(HexWords(2)) }"
    );
}
