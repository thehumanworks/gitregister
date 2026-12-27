//! `register_core::written`: which calls of a transcript wrote a block of lines, by hand and generated.

mod support;

use std::collections::BTreeSet;

use register_core::blame::{Blame, Hunk};
use register_core::ids::{CommitId, SessionKey};
use register_core::json::{Json, Limits, parse};
use register_core::written::{Block, Call, Ends, InTree, Tree, Wanted, line_block, with_started};
use support::{Rng, check};

const PATH: &str = "src/app.rs";
const FILE: &str = "/work/project/src/app.rs";

fn json(text: &str) -> Json {
    parse(text.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap()
}

/// When the commit was made.
const COMMITTED: u64 = 1_000;

/// Whether a call with these arguments that wrote this file wrote the lines.
fn wrote(file: &str, args: &Json, lines: &[&str]) -> bool {
    is_writing(&call(&[file.to_string()], args), lines, &[])
}

fn call<'c>(files: &'c [String], args: &'c Json) -> Call<'c> {
    Call {
        files,
        args: Some(args),
        at: None,
        has_failed: false,
    }
}

/// Whether a call wrote the lines of the file at [`PATH`], in a commit that has these files beside it.
fn is_writing(call: &Call<'_>, lines: &[&str], others: &[&str]) -> bool {
    is_writing_to(PATH, call, lines, &[files(others)])
}

fn files<'t>(names: &[&'t str]) -> Tree<'t> {
    names.iter().map(|name| (*name, InTree::File)).collect()
}

fn is_writing_to(path: &str, call: &Call<'_>, lines: &[&str], trees: &[Tree<'_>]) -> bool {
    let block = block(lines);
    let wanted = Wanted {
        path,
        block: &block,
        committed: COMMITTED,
    };
    let places = call.places(&wanted);
    let mut ends = Ends::default();
    for place in &places {
        ends.ask(place, path);
    }
    ends.answer(trees);
    places.iter().any(|place| ends.name(place, path))
}

fn block<'a>(lines: &[&'a str]) -> Block<'a> {
    Block::of(lines.iter().map(|line| line.as_bytes()))
}

const ONE: &str = "    let total = add(1, 2);";
const FIVE: [&str; 5] = ["fn main() {", ONE, "", "    println!(\"{total}\");", "}"];

// REQ-QUERY-004: a call that writes the whole file.
#[test]
fn a_write_of_the_whole_file() {
    let args = json(
        r#"{"file_path":"/work/project/src/app.rs","content":"fn main() {\n    let total = add(1, 2);\n\n    println!(\"{total}\");\n}\n"}"#,
    );
    assert!(wrote(FILE, &args, &[ONE]));
    assert!(wrote(FILE, &args, &FIVE));
    assert!(wrote(FILE, &args, &["fn main() {"]));
    assert!(wrote(FILE, &args, &["}"]));
    // The file of the commit is the one whose path the call names, not any that ends like it.
    assert!(wrote(PATH, &args, &[ONE]));
}

// REQ-QUERY-004: an edit whose new text has the line, and the arguments beside it.
#[test]
fn an_edit_whose_new_text_has_the_line() {
    let args = json(
        r#"{"old_string":"    let total = 3;","new_string":"    let total = add(1, 2);\n    let more = 1;","replace_all":false,"n":[1,null]}"#,
    );
    assert!(wrote(FILE, &args, &[ONE]));
    assert!(wrote(FILE, &args, &[ONE, "    let more = 1;"]));
    // Only whole lines count, in this order and without one between them.
    for lines in [
        &["let total = add(1, 2);"][..],
        &["    let total = add(1, 2)"],
        &["    let total = add(1, 2); "],
        &["    let more = 1;", ONE],
        &["    let more = 1;", ""],
        &["", ONE],
        &[ONE, "", "    let more = 1;"],
    ] {
        assert!(!wrote(FILE, &args, lines), "{lines:?}");
    }
    // The name of an argument is not one.
    let args = json(r#"{"    let total = add(1, 2);":"x"}"#);
    assert!(!wrote(FILE, &args, &[ONE]));
}

// REQ-QUERY-004, DECISIONS D74: the text that a call takes away was there before the call.
#[test]
fn the_text_that_a_call_takes_away() {
    let args = |old: &str, new: &str| {
        let text = |lines: &str| Json::String(lines.to_string());
        Json::Object(vec![
            ("old_string".to_string(), text(old)),
            ("new_string".to_string(), text(new)),
        ])
    };
    // A line that was replaced, and one that was taken away.
    assert!(!wrote(FILE, &args(ONE, "    let total = 3;"), &[ONE]));
    assert!(!wrote(FILE, &args(ONE, ""), &[ONE]));
    // Lines that the new text repeats are not of this call, and the one between them is. So is a line together with one that
    // it did not stand beside before.
    let more = "    let more = 1;";
    let around = args(
        &["fn main() {", ONE, "}"].join("\n"),
        &["fn main() {", ONE, more, "}"].join("\n"),
    );
    for lines in [&["fn main() {"][..], &[ONE], &["}"], &["fn main() {", ONE]] {
        assert!(!wrote(FILE, &around, lines), "{lines:?}");
    }
    for lines in [&[more][..], &[ONE, more], &["fn main() {", ONE, more, "}"]] {
        assert!(wrote(FILE, &around, lines), "{lines:?}");
    }
    // The old text is read as any other: whole lines, with or without a CR at the end.
    assert!(!wrote(
        FILE,
        &args(&format!("{ONE}\r\n"), &format!("{ONE}\n{more}")),
        &[ONE]
    ));
    assert!(wrote(FILE, &args("let total = add(1, 2);", ONE), &[ONE]));
}

// REQ-QUERY-004, DECISIONS D74: one edit of several that takes the lines away is enough, wherever it stands.
#[test]
fn the_old_text_in_an_array_of_edits() {
    let taken = format!(r#"{{"old_string":"{ONE}","new_string":"x"}}"#);
    let given = format!(r#"{{"old_string":"x","new_string":"{ONE}"}}"#);
    for (edits, expected) in [
        (vec![&taken], false),
        (vec![&given], true),
        (vec![&given, &given], true),
        (vec![&taken, &given], false),
        (vec![&given, &taken], false),
    ] {
        let edits: Vec<&str> = edits.into_iter().map(String::as_str).collect();
        let args = format!(r#"{{"file_path":"{FILE}","edits":[{}]}}"#, edits.join(","));
        assert_eq!(wrote(FILE, &json(&args), &[ONE]), expected, "{args}");
    }
    // Text in pieces under such a key is old text too.
    for old in [
        format!(r#"["x","{ONE}"]"#),
        format!(r#"[{{"text":"{ONE}"}}]"#),
    ] {
        let args = json(&format!(r#"{{"old_string":{old},"new_string":"{ONE}"}}"#));
        assert!(!wrote(FILE, &args, &[ONE]), "{old}");
    }
}

// REQ-QUERY-004, DECISIONS D74: four names in any spelling. For a tool with others the old text is an argument like any other,
// which is the limit that ARCHITECTURE section 5.7 states.
#[test]
fn the_names_of_the_old_text() {
    let under = |name: &str| {
        let args = Json::Object(vec![(name.to_string(), Json::String(ONE.to_string()))]);
        wrote(FILE, &args, &[ONE])
    };
    for name in [
        "old_string",
        "oldString",
        "OldString",
        "oldstring",
        "old_str",
        "oldStr",
        "OLD_STR",
        "old_text",
        "oldText",
        "TargetContent",
        "targetContent",
        "target_content",
        "_old__str_",
    ] {
        assert!(!under(name), "{name}");
    }
    for name in [
        "new_string",
        "content",
        "old",
        "before",
        "search",
        "old_strings",
        "an_old_string",
        "old-string",
        "old string",
        "old_st",
        "target",
        "_",
        "",
    ] {
        assert!(under(name), "{name}");
    }
    // The name is that of a member, and not a text.
    let args = json(&format!(r#"{{"name":"old_string","value":"{ONE}"}}"#));
    assert!(wrote(FILE, &args, &[ONE]));
}

// REQ-QUERY-004, ARCHITECTURE section 5.7: a patch has a `+` before each line that it adds, and all lines of the block are
// read in the same way.
#[test]
fn a_patch_with_the_lines_that_it_adds() {
    let args = json(
        r#"{"changes":{"/work/project/src/app.rs":{"type":"update","unified_diff":"@@ -1 +1,3 @@\n fn main() {\n-    let total = 3;\n+    let total = add(1, 2);\n+\n+    println!(\"{total}\");\n }\n"}}}"#,
    );
    assert!(wrote(FILE, &args, &[ONE]));
    assert!(wrote(FILE, &args, &FIVE[1..4]));
    // The braces were there before. As a line of the patch one has a space before it.
    assert!(!wrote(FILE, &args, &FIVE));
    assert!(!wrote(FILE, &args, &["}"]));
    assert!(wrote(FILE, &args, &[" }"]));
    // Removed is not written, one sign is taken away and not two, and no line is read in another way than the others.
    assert!(!wrote(FILE, &args, &["    let total = 3;"]));
    assert!(!wrote(
        FILE,
        &json(r#"["++ a sum of it"]"#),
        &[" a sum of it"]
    ));
    assert!(wrote(
        FILE,
        &json(r#"["++ a sum of it"]"#),
        &["+ a sum of it"]
    ));
    assert!(wrote(
        FILE,
        &json(r#"["+ a sum of it"]"#),
        &["+ a sum of it"]
    ));
    let mixed = json(r#"["+first of two\nsecond of two"]"#);
    assert!(!wrote(FILE, &mixed, &["first of two", "second of two"]));
    assert!(wrote(FILE, &mixed, &["+first of two", "second of two"]));
}

// REQ-QUERY-004: the same text in a call that wrote another file is no evidence for this one.
#[test]
fn a_call_that_wrote_another_file() {
    let args = json(r#"{"content":"    let total = add(1, 2);\n"}"#);
    assert!(wrote(FILE, &args, &[ONE]));
    for file in [
        "/work/project/src/other.rs",
        "/work/project/other/src/app.rs.bak",
        "/work/project/old_src/app.rs",
        "/work/project/src/app.rs/",
        "/work/project/SRC/app.rs",
        "project/src/app.rs",
        "app.rs",
        "",
        "/",
    ] {
        assert!(!wrote(file, &args, &[ONE]), "{file}");
    }
    assert!(!is_writing(&call(&[], &args), &[ONE], &[]));
    // A call without arguments, and a path that is none.
    let files = [FILE.to_string()];
    let some = call(&files, &args);
    assert!(!is_writing(&Call { args: None, ..some }, &[ONE], &[]));
    assert!(!is_writing_to("", &some, &[ONE], &[]));
}

// REQ-QUERY-004, DECISIONS D79: of two files of the commit whose paths end alike a call wrote the one with the longer path.
#[test]
fn a_file_with_the_same_name_in_a_directory() {
    let args = json(r#"{"content":"    let total = add(1, 2);\n"}"#);
    let named =
        |file: &str, others: &[&str]| is_writing(&call(&[file.to_string()], &args), &[ONE], others);
    let worktree = "/work/project/.claude/worktrees/x/src/app.rs";
    for file in [FILE, worktree, "/src/app.rs", PATH] {
        assert!(named(file, &[]), "{file}");
        // Other files, and one whose path is that of no end.
        let others = ["app.rs", "lib/src/app.rs", "ect/src/app.rs", "src/app.rs/x"];
        assert!(named(file, &others), "{file}");
    }
    assert!(!named(FILE, &["project/src/app.rs"]));
    assert!(!named(FILE, &["work/project/src/app.rs"]));
    assert!(!named(worktree, &["worktrees/x/src/app.rs"]));
    // The commit has this path from its top, whatever else it has.
    assert!(named(PATH, &["project/src/app.rs"]));
}

// REQ-QUERY-004, DECISIONS D84: the blamed commit and the one that the blame started from both say which files there are, and
// behind a submodule or a link nobody knows.
#[test]
fn a_file_that_one_of_two_trees_has() {
    let args = json(r#"{"content":"    let total = add(1, 2);\n"}"#);
    let place = "/work/project/lib/src/app.rs".to_string();
    let named = |trees: &[Tree<'_>]| {
        is_writing_to(
            PATH,
            &call(std::slice::from_ref(&place), &args),
            &[ONE],
            trees,
        )
    };
    let nothing = files(&["src/app.rs", "other"]);
    let longer = files(&["project/lib/src/app.rs"]);
    assert!(named(&[files(&[])]) && named(&[nothing.clone(), nothing.clone()]));
    assert!(!named(&[longer.clone(), nothing.clone()]));
    assert!(!named(&[nothing.clone(), longer]));
    // Without an answer nothing is claimed.
    assert!(!named(&[]));
    for kind in [InTree::Link, InTree::Submodule] {
        // Every directory of an end, those among them that the file itself has.
        for wall in [
            "lib",
            "lib/src",
            "project",
            "project/lib",
            "work",
            "work/project/lib/src",
        ] {
            let tree = Tree::from([(wall, kind)]);
            assert!(!named(std::slice::from_ref(&tree)), "{kind:?} {wall}");
            assert!(!named(&[nothing.clone(), tree]), "{kind:?} {wall}");
        }
        // Not above the file by its path from the top, and in the way of no end.
        for beside in ["src", "app", "li", "lib/sr", "project/src", "b/src"] {
            assert!(named(&[Tree::from([(beside, kind)])]), "{kind:?} {beside}");
        }
    }
    // A link with the name of the file is a file of the commit, and a submodule with it is none. A file is in nobody's way.
    let end = "lib/src/app.rs";
    assert!(!named(&[Tree::from([(end, InTree::Link)])]));
    assert!(named(&[Tree::from([(end, InTree::Submodule)])]));
    assert!(named(&[Tree::from([("lib", InTree::File)])]));
}

// REQ-QUERY-004, DECISIONS D79, ARCHITECTURE section 5.7: what is asked, and that an end which is not asked, or not answered,
// counts as a file.
#[test]
fn the_ends_that_are_asked() {
    let mut ends = Ends::default();
    ends.ask(FILE, PATH);
    ends.ask(FILE, PATH);
    ends.ask("/other/project/src/app.rs", PATH);
    ends.ask(PATH, PATH);
    ends.ask("/work/project/src/other.rs", PATH);
    assert_eq!(
        ends.asked().collect::<Vec<_>>(),
        [
            "other",
            "other/project",
            "other/project/src",
            "other/project/src/app.rs",
            "project",
            "project/src",
            "project/src/app.rs",
            "work",
            "work/project",
            "work/project/src",
            "work/project/src/app.rs"
        ]
    );
    assert!(!ends.name(FILE, PATH));
    assert!(ends.name(PATH, PATH));
    ends.answer(&[files(&["other/project/src/app.rs"])]);
    assert!(ends.name(FILE, PATH));
    assert!(!ends.name("/other/project/src/app.rs", PATH));
    assert!(!ends.name("/third/project/src/app.rs", PATH));

    // 64 ends, and no more.
    let deep = |levels: usize| format!("/{}{PATH}", "d/".repeat(levels));
    let args = json(r#"{"content":"    let total = add(1, 2);\n"}"#);
    for (levels, expected) in [(64, true), (65, false), (5_000, false)] {
        let files = [deep(levels)];
        assert_eq!(is_writing(&call(&files, &args), &[ONE], &[]), expected);
    }
    // Those that no path of a commit is.
    for file in [
        "/work//src/app.rs",
        "/work/./src/app.rs",
        "/work/x/../src/app.rs",
        "/work/a\0b/src/app.rs",
    ] {
        assert!(!wrote(file, &args, &[ONE]), "{file}");
    }
    for file in ["a b\n:-é*", ":(top)x", "--output=x"] {
        assert!(wrote(&format!("/work/{file}/src/app.rs"), &args, &[ONE]));
    }
    let long = |length: usize| format!("/{}/{PATH}", "x".repeat(length - PATH.len() - 1));
    assert!(wrote(&long(4_096), &args, &[ONE]));
    assert!(!wrote(&long(4_097), &args, &[ONE]));
}

// REQ-NFR-005, DECISIONS D79: a transcript can name any number of files. What does not fit into one question is not asked.
#[test]
fn a_question_has_an_end() {
    let place = |number: usize| format!("/{number:0>99}/{PATH}");
    let mut ends = Ends::default();
    // One that would be too much alone. It takes no room from the others.
    let deep: String = (0..64).map(|level| format!("/{level:0>30}")).collect();
    let deep = format!("{deep}/{PATH}");
    ends.ask(&deep, PATH);
    assert_eq!(ends.asked().count(), 0);
    for number in 0..10_000 {
        ends.ask(&place(number), PATH);
    }
    let asked: usize = ends.asked().map(str::len).sum();
    assert!((60_000..=65_536).contains(&asked), "{asked}");
    ends.answer(&[files(&[])]);
    assert!(ends.name(&place(0), PATH) && !ends.name(&deep, PATH));
    assert!(!ends.name(&place(9_999), PATH));
}

// REQ-NFR-005, DECISIONS D79: 64 KiB of names are asked for, and not a byte more.
#[test]
fn a_question_of_64_kib() {
    // A directory of this many letters and the file `f` in it are two more than twice as many bytes.
    let asked = |last: usize| {
        let mut ends = Ends::default();
        for letter in ["a", "b", "c", "d", "e", "g", "h", "i"] {
            ends.ask(&format!("/{}/f", letter.repeat(4_094)), "f");
        }
        ends.ask(&format!("/{}/f", "j".repeat(last)), "f");
        ends.asked().map(str::len).sum::<usize>()
    };
    assert_eq!(asked(7), 65_536);
    assert_eq!(asked(8), 65_520);
}

// REQ-QUERY-004, DECISIONS D79: of a call that wrote several files only what stands below the name of a file is of that file.
#[test]
fn a_call_that_wrote_several_files() {
    let files = ["/work/project/src/other.rs", FILE].map(str::to_string);
    let holds = |args: &str, lines: &[&str]| is_writing(&call(&files, &json(args)), lines, &[]);
    let of = |file: &str| {
        format!(
            r#"{{"changes":{{"{file}":{{"type":"add","content":["{ONE}\n"]}},"/x":"a second line"}}}}"#
        )
    };
    assert!(holds(&of(FILE), &[ONE]));
    assert!(!holds(&of(FILE), &["a second line"]));
    assert!(!holds(&of(&files[0]), &[ONE]));
    // The name has to be the whole path, as it is among the files.
    for name in [PATH, "src/app.rs", "/work/project/src/app.rs/", ""] {
        assert!(!holds(&of(name), &[ONE]), "{name}");
    }
    // Nobody can tell which file a text without such a name is for.
    let input = format!(r#"{{"input":"{ONE}","file_path":"{FILE}"}}"#);
    assert!(!holds(&input, &[ONE]));
    // One file is one, however often it is named.
    let twice = [FILE, FILE].map(str::to_string);
    assert!(is_writing(&call(&twice, &json(&input)), &[ONE], &[]));

    // Two names that both can be the file: the one that is it has to have the line.
    let both = ["/work/project/docs/src/app.rs", FILE].map(str::to_string);
    let args = json(&of(&both[0]));
    assert!(is_writing(&call(&both, &args), &[ONE], &[]));
    assert!(!is_writing(
        &call(&both, &args),
        &[ONE],
        &["docs/src/app.rs"]
    ));
    let args = json(&of(FILE));
    assert!(is_writing(
        &call(&both, &args),
        &[ONE],
        &["docs/src/app.rs"]
    ));
    // Below both names it is a text of either.
    for [outer, inner] in [[&both[0], &both[1]], [&both[1], &both[0]]] {
        let args = json(&format!(r#"{{"{outer}":[{{"x":{{"{inner}":"{ONE}"}}}}]}}"#));
        for others in [&[][..], &["docs/src/app.rs"]] {
            assert!(is_writing(&call(&both, &args), &[ONE], others), "{outer}");
        }
        assert!(!is_writing(
            &call(&both, &args),
            &[ONE],
            &["docs/src/app.rs", "project/src/app.rs"]
        ));
    }
}

// REQ-QUERY-004, DECISIONS D79: a patch has a deleted file with everything that it held.
#[test]
fn a_file_that_was_deleted() {
    let args = |kind: &str| {
        json(&format!(
            r#"{{"changes":{{"{FILE}":{{"content":"{ONE}\n","type":{kind}}}}}}}"#
        ))
    };
    assert!(!wrote(FILE, &args(r#""delete""#), &[ONE]));
    for kind in [
        r#""add""#,
        r#""Delete""#,
        r#""deleted""#,
        "null",
        r#"["delete"]"#,
    ] {
        assert!(wrote(FILE, &args(kind), &[ONE]), "{kind}");
    }
    // However deep below it, and also when another string of the call has the lines.
    let deep = format!(r#"[{{"type":"delete","x":[{{"y":"{ONE}"}}]}},"{ONE}"]"#);
    assert!(!wrote(FILE, &json(&deep), &[ONE]));
    // What stands beside it is not below it.
    let beside = format!(r#"[{{"type":"delete","x":"y"}},"{ONE}"]"#);
    assert!(wrote(FILE, &json(&beside), &[ONE]));
}

// REQ-QUERY-004, DECISIONS D79: a call after the commit, and one that failed.
#[test]
fn a_call_that_was_too_late_or_failed() {
    let args = json(r#"["    let total = add(1, 2);"]"#);
    let files = [FILE.to_string()];
    let of = |at: Option<u64>, has_failed: bool| {
        let call = Call {
            at,
            has_failed,
            ..call(&files, &args)
        };
        is_writing(&call, &[ONE], &[])
    };
    for at in [None, Some(0), Some(COMMITTED - 1), Some(COMMITTED)] {
        assert!(of(at, false), "{at:?}");
        assert!(!of(at, true), "{at:?}");
    }
    for at in [COMMITTED + 1, u64::MAX] {
        assert!(!of(Some(at), false), "{at}");
    }
}

// REQ-QUERY-004: lines that no single argument has together were not written together.
#[test]
fn a_block_that_no_argument_has_whole() {
    let split = json(r#"{"a":"fn main() {\n    let total = add(1, 2);","b":"\n}"}"#);
    assert!(wrote(FILE, &split, &FIVE[..2]));
    assert!(!wrote(FILE, &split, &["fn main() {", ONE, "", "}"]));
    let list = json(r#"["first of two","second of two"]"#);
    assert!(!wrote(FILE, &list, &["first of two", "second of two"]));
    // Four of its five lines, at either end, or with another one in the middle.
    for four in [&FIVE[..4], &FIVE[1..]] {
        let args = Json::Array(vec![Json::String(four.join("\n"))]);
        assert!(wrote(FILE, &args, four));
        assert!(!wrote(FILE, &args, &FIVE));
    }
    let mut other = FIVE;
    other[2] = "    // more";
    assert!(!wrote(FILE, &Json::String(other.join("\n")), &FIVE));
    // It starts again where a first try failed.
    let again = Json::String([&FIVE[..3], &FIVE].concat().join("\n"));
    assert!(wrote(FILE, &again, &FIVE));
    // Nothing is written by nobody.
    assert!(!wrote(FILE, &again, &[]));
}

// REQ-QUERY-004, ARCHITECTURE section 5.7: a CR at the end of a line of an argument does not count, and one at the end of a
// line of the file, which Git gives with it, does not either.
#[test]
fn lines_that_end_with_cr() {
    let args = json(r#"["fn main() {\r\n    let total = add(1, 2);\r\n\r\n}\r"]"#);
    let plain = ["fn main() {", ONE, "", "}"];
    assert!(wrote(FILE, &args, &plain));
    let with_cr: Vec<String> = plain.iter().map(|line| format!("{line}\r")).collect();
    let with_cr: Vec<&str> = with_cr.iter().map(String::as_str).collect();
    assert!(wrote(FILE, &args, &with_cr));
    assert!(wrote(FILE, &Json::String(plain.join("\n")), &with_cr));
    let patch = json(r#"["+fn main() {\r\n+    let total = add(1, 2);\r\n+\r\n+}\r"]"#);
    assert!(wrote(FILE, &patch, &plain));
    // One of them, and only at the end.
    assert!(!wrote(
        FILE,
        &json(r#"["a line of it\r\r"]"#),
        &["a line of it"]
    ));
    assert!(!wrote(
        FILE,
        &json(r#"["a line\r of it"]"#),
        &["a line of it"]
    ));
    assert!(!wrote(FILE, &json(r#"["a line\r of it"]"#), &["a line"]));
}

// REQ-NFR-008: however deep the text stands.
#[test]
fn an_argument_deep_inside() {
    for (open, close) in [("[", "]"), ("{\"a\":", "}"), ("[1,{\"b\":[],\"a\":", "}]")] {
        let levels = 60 / open.matches(['[', '{']).count().min(2);
        let text = format!(
            "{}\"x\\n{ONE}\\ny\"{}",
            open.repeat(levels),
            close.repeat(levels)
        );
        assert!(wrote(FILE, &json(&text), &[ONE]), "{open}");
    }
    // Deeper than the reader lets anything be, and it takes no stack.
    let mut deep = Json::String(ONE.to_string());
    for _ in 0..5_000 {
        deep = Json::Array(vec![deep]);
    }
    assert!(wrote(FILE, &deep, &[ONE]));
}

fn commit(digit: &str) -> CommitId {
    CommitId::new(&digit.repeat(40)).unwrap()
}

/// A blame of lines, each with the digit of its commit and its number there. A `-` is not committed.
fn blame<'a>(first: u64, lines: &[(&str, u64, &'a str)]) -> Blame<'a> {
    let mut blame = Blame::default();
    for ((digit, original, text), start) in lines.iter().zip(first..) {
        let commit = (*digit != "-").then(|| commit(digit));
        blame.lines.push(text.as_bytes());
        if let Some(last) = blame.hunks.last_mut()
            && last.commit == commit
            && last.original_start + last.lines == *original
        {
            last.lines += 1;
            continue;
        }
        blame.hunks.push(Hunk {
            start,
            lines: 1,
            commit,
            original_start: *original,
            original_path: "f".into(),
        });
    }
    blame
}

/// The block of a line, and whether it is long enough to tell.
fn block_of(blame: &Blame<'_>, line: u64) -> Option<(Vec<String>, bool)> {
    let (hunk, block) = line_block(blame, line)?;
    assert!(hunk.start <= line && line < hunk.start + hunk.lines);
    let lines = block.lines().iter();
    let lines = lines.map(|line| String::from_utf8_lossy(line).into_owned());
    Some((lines.collect(), block.can_tell()))
}

fn some(lines: &[&str], can_tell: bool) -> Option<(Vec<String>, bool)> {
    let lines = lines.iter().map(|line| line.to_string());
    Some((lines.collect(), can_tell))
}

// REQ-QUERY-004, ARCHITECTURE section 5.7: a line of 12 bytes that are not blanks stands for itself, and a shorter one has its
// neighbours with it.
#[test]
fn a_short_line_has_its_neighbours() {
    let twelve = "  a b\tcdefghijkl \r";
    let eleven = "  a b\tcdefghijk \r";
    let lines = [
        ("a", 1, "one"),
        ("a", 2, "two"),
        ("a", 3, twelve),
        ("a", 4, eleven),
        ("a", 5, "five"),
        ("a", 6, ""),
        ("a", 7, "seven"),
        ("a", 8, "eight"),
    ];
    // The part of a file that starts at its line 11.
    let blame = blame(11, &lines);
    assert_eq!(block_of(&blame, 13), some(&[twelve], true));
    let texts = lines.map(|(.., text)| text);
    assert_eq!(block_of(&blame, 14), some(&texts[1..6], true));
    assert_eq!(block_of(&blame, 11), some(&texts[..3], true));
    assert_eq!(block_of(&blame, 12), some(&texts[..4], true));
    assert_eq!(block_of(&blame, 16), some(&texts[3..8], true));
    assert_eq!(block_of(&blame, 18), some(&texts[5..], false));
    for line in [0, 1, 10, 19, u64::MAX] {
        assert_eq!(block_of(&blame, line), None, "{line}");
    }
    // Bytes are counted, not characters.
    let bytes = self::blame(1, &[("a", 1, "éééééé")]);
    assert_eq!(block_of(&bytes, 1), some(&["éééééé"], true));
}

// REQ-QUERY-004, ARCHITECTURE section 5.7: a neighbour counts when it is of the same commit and stood beside the line there.
#[test]
fn a_neighbour_of_another_commit_is_none() {
    let long = "a line that is long";
    let of = |lines: &[(&str, u64, &'static str)], line| block_of(&blame(1, lines), line);
    // Those of another commit, or that are not committed.
    for other in ["b", "-"] {
        let lines = [(other, 1, long), ("a", 2, "}"), (other, 3, long)];
        assert_eq!(of(&lines, 2), some(&["}"], false));
    }
    // Lines of the same commit with one of another between them, or that stood apart there.
    let lines = [("a", 1, long), ("b", 9, "x"), ("a", 2, "}"), ("a", 3, "")];
    assert_eq!(of(&lines, 3), some(&["}", ""], false));
    let lines = [("a", 1, long), ("a", 5, "}"), ("a", 6, "{"), ("a", 8, long)];
    assert_eq!(of(&lines, 2), some(&["}", "{"], false));
    // What is on the one side does not keep the other away.
    let lines = [("b", 1, long), ("a", 2, "}"), ("a", 3, long)];
    assert_eq!(of(&lines, 2), some(&["}", long], true));
    let lines = [("a", 1, long), ("a", 2, "}"), ("b", 3, long)];
    assert_eq!(of(&lines, 2), some(&[long, "}"], true));
    assert_eq!(block_of(&Blame::default(), 1), None);
}

fn keys(names: &[&str]) -> BTreeSet<SessionKey> {
    let keys = names
        .iter()
        .map(|name| SessionKey::new(&format!("codex:{name}")));
    keys.map(Option::unwrap).collect()
}

// REQ-QUERY-004, REQ-CAPTURE-010, ARCHITECTURE section 5.7: the sessions that the linked ones started, three levels deep.
#[test]
fn the_sessions_that_were_started() {
    let find = |linked: &[&str], started: &[(&str, &str)]| {
        let started = started.iter().map(|(session, parent)| {
            let [session, parent] =
                [session, parent].map(|name| keys(&[name]).pop_first().unwrap());
            (session, parent)
        });
        with_started(&keys(linked), started)
    };
    // The order in which they are known says nothing.
    let chain = [("4", "3"), ("2", "1"), ("5", "4"), ("3", "2"), ("1", "0")];
    assert_eq!(find(&["0"], &chain), keys(&["0", "1", "2", "3"]));
    assert_eq!(
        find(&["0", "2"], &chain),
        keys(&["0", "1", "2", "3", "4", "5"])
    );
    assert_eq!(find(&["5"], &chain), keys(&["5"]));
    assert_eq!(find(&[], &chain), keys(&[]));
    // Several of one, one of nobody, and some that say that they started each other.
    let more = [("a", "0"), ("b", "0"), ("c", "x"), ("0", "a"), ("d", "d")];
    assert_eq!(find(&["0"], &more), keys(&["0", "a", "b"]));
    assert_eq!(find(&["d", "x"], &more), keys(&["c", "d", "x"]));
}

/// A line of few letters, so that lines are often equal, and often nearly.
fn line(rng: &mut Rng) -> String {
    let count = rng.below(3);
    let letters: Vec<&str> = (0..count)
        .map(|_| *rng.pick(&["a", "+", "\r", " ", "é"]))
        .collect();
    letters.concat()
}

/// The file that the generated calls are asked about, and paths that calls can say.
const SHORT: &str = "f";
const PLACES: [&str; 10] = [
    "/f", "/r/f", "/r/d/f", "/r/d/d/f", "f", "d/f", "/r/g", "/r//f", "/r/../f", "/r/-d/f",
];

/// A call with everything that the answer depends on.
#[derive(Debug)]
struct Case {
    files: Vec<String>,
    args: Json,
    at: Option<u64>,
    has_failed: bool,
    block: Vec<String>,
    /// What the blamed commit has, and what the one has that the blame started from, when it is another one.
    trees: Vec<Tree<'static>>,
}

fn case(rng: &mut Rng, size: usize) -> Case {
    let files = (0..1 + rng.below(3)).map(|_| rng.pick(&PLACES).to_string());
    let files = files.collect();
    let args = Json::Array((0..3).map(|_| value(rng, size)).collect());
    let mut block: Vec<String> = (0..1 + rng.below(3)).map(|_| line(rng)).collect();
    // Most often lines that the arguments have.
    let mut texts = texts(&args, false, &[]);
    texts.retain(|text| !text.lines.is_empty());
    if !texts.is_empty() && rng.below(4) > 0 {
        let lines = &texts[rng.below(texts.len())].lines;
        let from = rng.below(lines.len());
        let count = 1 + rng.below((lines.len() - from).min(3));
        let lines = lines[from..from + count].iter();
        block = lines.map(|line| line.to_string()).collect();
    }
    Case {
        files,
        block,
        args,
        at: *rng.pick(&[
            None,
            Some(COMMITTED - 1),
            Some(COMMITTED),
            Some(COMMITTED + 1),
        ]),
        has_failed: rng.below(8) == 0,
        trees: (0..1 + rng.below(2)).map(|_| tree(rng)).collect(),
    }
}

fn tree(rng: &mut Rng) -> Tree<'static> {
    let names = [
        "d/f", "d/d/f", "r/f", "r/d/f", "-d/f", "g", "x/f", "d", "r", "r/d", "d/d", "-d",
    ];
    let kinds = [InTree::File, InTree::File, InTree::Link, InTree::Submodule];
    let count = rng.below(3);
    let entries = (0..count).map(|_| (*rng.pick(&names), *rng.pick(&kinds)));
    entries.collect()
}

fn value(rng: &mut Rng, size: usize) -> Json {
    match rng.below(if size < 2 { 4 } else { 8 }) {
        0 => Json::Null,
        1 => Json::Number("7".to_string()),
        4 | 5 => Json::Array((0..rng.below(4)).map(|_| value(rng, size / 2)).collect()),
        6 | 7 => {
            let member = |rng: &mut Rng| {
                let name = match rng.below(9) {
                    0 => rng.pick(&["old_string", "OLD_STR", "oldText", "TargetContent"]),
                    1 => {
                        let kind = rng.pick(&["delete", "delete", "add"]);
                        return ("type".to_string(), Json::String(kind.to_string()));
                    }
                    2..6 => rng.pick(&PLACES),
                    _ => "new",
                };
                (name.to_string(), value(rng, size / 2))
            };
            Json::Object((0..rng.below(4)).map(|_| member(rng)).collect())
        }
        _ => {
            let lines: Vec<String> = (0..rng.below(7)).map(|_| line(rng)).collect();
            let end = *rng.pick(&["", "\n"]);
            Json::String(lines.join("\n") + end)
        }
    }
}

/// A string of the arguments, as the specification sees it.
struct Text<'j> {
    lines: Vec<&'j str>,
    /// Whether the call takes it away.
    is_old: bool,
    /// The names of the members that it stands below.
    below: Vec<&'j str>,
}

fn texts<'j>(json: &'j Json, is_old: bool, below: &[&'j str]) -> Vec<Text<'j>> {
    match json {
        Json::String(text) => {
            let mut lines: Vec<&str> = text.split('\n').collect();
            // What follows the last line feed is a line only when there is something.
            if lines.last() == Some(&"") {
                lines.pop();
            }
            vec![Text {
                lines,
                is_old,
                below: below.to_vec(),
            }]
        }
        Json::Array(items) => items
            .iter()
            .flat_map(|one| texts(one, is_old, below))
            .collect(),
        Json::Object(members) => {
            let is_delete = |(name, one): &(String, Json)| {
                name == "type" && *one == Json::String("delete".to_string())
            };
            let is_old = is_old || members.iter().any(is_delete);
            let of = |(name, one): &'j (String, Json)| {
                let plain = name.to_lowercase().replace('_', "");
                let old = ["oldstring", "oldstr", "oldtext", "targetcontent"];
                let below = [below, &[name.as_str()]].concat();
                texts(one, is_old || old.contains(&plain.as_str()), &below)
            };
            members.iter().flat_map(of).collect()
        }
        _ => Vec::new(),
    }
}

fn has_block(lines: &[&str], block: &[String]) -> bool {
    let bare = |line: &str| line.strip_suffix('\r').unwrap_or(line).to_string();
    let block: Vec<String> = block.iter().map(|line| bare(line)).collect();
    lines.windows(block.len()).any(|lines| {
        let as_is: Vec<String> = lines.iter().map(|line| bare(line)).collect();
        let added = lines.iter().map(|line| line.strip_prefix('+').map(bare));
        as_is == block || added.collect::<Option<Vec<String>>>() == Some(block.clone())
    })
}

/// Whether a path of a call is that of [`SHORT`] in commits that have this.
fn is_named(place: &str, trees: &[Tree<'_>]) -> bool {
    if place == SHORT {
        return true;
    }
    let parts: Vec<&str> = place.split('/').collect();
    let is_absolute = parts[0].is_empty() && parts.len() > 1;
    let longer = 1..parts.len() - 1;
    is_absolute
        && parts.last() == Some(&SHORT)
        && longer.into_iter().all(|from| {
            let end = &parts[from..];
            let cannot_be_asked = end.iter().any(|part| ["", ".", ".."].contains(part));
            let is_file = trees.iter().any(|tree| {
                let of = |count: usize| tree.get(end[..count].join("/").as_str()).copied();
                let is_there = [Some(InTree::File), Some(InTree::Link)].contains(&of(end.len()));
                let walls = [Some(InTree::Link), Some(InTree::Submodule)];
                is_there || (1..end.len()).any(|count| walls.contains(&of(count)))
            });
            !cannot_be_asked && !is_file
        })
}

/// The answer as the specification gives it, rule by rule.
fn is_expected(case: &Case) -> bool {
    let texts = texts(&case.args, false, &[]);
    let (old, given): (Vec<_>, Vec<_>) = texts
        .iter()
        .filter(|text| has_block(&text.lines, &case.block))
        .partition(|text| text.is_old);
    let is_one = case.files.iter().collect::<BTreeSet<_>>().len() == 1;
    let is_late = case.at.is_some_and(|at| at > COMMITTED);
    let is_of = |file: &String| {
        is_named(file, &case.trees)
            && given
                .iter()
                .any(|text| is_one || text.below.contains(&file.as_str()))
    };
    old.is_empty() && !is_late && !case.has_failed && case.files.iter().any(is_of)
}

// REQ-QUERY-004, REQ-NFR-008: whatever a call is, the answer is the one that the specification gives.
#[test]
fn any_call_has_the_answer_of_the_specification() {
    let answer = |case: &Case| {
        let block: Vec<&str> = case.block.iter().map(String::as_str).collect();
        let call = Call {
            files: &case.files,
            args: Some(&case.args),
            at: case.at,
            has_failed: case.has_failed,
        };
        is_writing_to(SHORT, &call, &block, &case.trees)
    };
    check(200_000, 16, case, |case| answer(case) == is_expected(case));
    // Both answers are there to be compared, and for each rule calls that nothing but this rule takes away.
    let mut yes = 0;
    let mut alone = [0; 7];
    for seed in 0..40_000 {
        let mut case = case(&mut Rng::new(seed), 14);
        if is_expected(&case) {
            yes += 1;
            continue;
        }
        let trees = case.trees.clone();
        case.trees = vec![Tree::new()];
        alone[0] += usize::from(is_expected(&case));
        // Only the second tree, and only what is in the way.
        case.trees = trees[..1].to_vec();
        alone[5] += usize::from(is_expected(&case));
        case.trees = trees.clone();
        for tree in &mut case.trees {
            tree.retain(|_, kind| *kind == InTree::File);
        }
        alone[6] += usize::from(is_expected(&case));
        case.trees = trees;
        let at = case.at.take();
        alone[1] += usize::from(is_expected(&case));
        case.at = at;
        let has_failed = std::mem::replace(&mut case.has_failed, false);
        alone[2] += usize::from(is_expected(&case));
        case.has_failed = has_failed;
        let args = case.args.clone();
        case.args = without_old_text(&args);
        alone[3] += usize::from(is_expected(&case));
        case.args = args;
        let named = case.files.clone().into_iter();
        case.files = named.filter(|file| is_named(file, &case.trees)).collect();
        case.files.truncate(1);
        alone[4] += usize::from(is_expected(&case));
    }
    assert!((2_000..38_000).contains(&yes), "{yes}");
    assert!(alone.iter().all(|count| *count >= 50), "{alone:?}");
}

/// The arguments without what a call takes away.
fn without_old_text(json: &Json) -> Json {
    match json {
        Json::Array(items) => Json::Array(items.iter().map(without_old_text).collect()),
        Json::Object(members) => {
            let is_kept = |(name, _): &&(String, Json)| name == "new" || name.contains('f');
            let is_deleted = members
                .iter()
                .any(|(name, one)| name == "type" && one.as_str() == Some("delete"));
            let kept = members.iter().filter(|_| !is_deleted).filter(is_kept);
            Json::Object(
                kept.map(|(name, one)| (name.clone(), without_old_text(one)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

// REQ-QUERY-004, REQ-NFR-008: the block of any line of any blame has the line, at most two more on each side, and lines of one
// commit alone that stood together.
#[test]
fn any_line_has_a_block_of_its_own_commit() {
    let generate = |rng: &mut Rng, size: usize| -> Vec<(&'static str, u64, &'static str)> {
        let texts = ["", "}", " \t", "abcdef", "abcdefabcdef"];
        let count = rng.below(size);
        let one = |_| {
            (
                *rng.pick(&["a", "a", "b", "-"]),
                1 + rng.below(4) as u64,
                *rng.pick(&texts),
            )
        };
        let mut lines: Vec<_> = (0..count).map(one).collect();
        // Most go on from the one before.
        for at in 1..lines.len() {
            if rng.below(4) > 0 {
                lines[at].1 = lines[at - 1].1 + 1;
            }
        }
        lines
    };
    let holds = |lines: &Vec<(&'static str, u64, &'static str)>| {
        let blame = blame(5, lines);
        lines
            .iter()
            .enumerate()
            .all(|(at, (digit, original, text))| {
                let belongs = |other: usize| {
                    let (from, to) = (at.min(other), at.max(other));
                    let part = &lines[from..=to];
                    let is_next = |two: &[(&str, u64, &str)]| two[0].1 + 1 == two[1].1;
                    part.iter().all(|one| one.0 == *digit) && part.windows(2).all(is_next)
                };
                let count = |text: &str| text.bytes().filter(|byte| !b" \t".contains(byte)).count();
                let near =
                    (at.saturating_sub(2)..lines.len().min(at + 3)).filter(|other| belongs(*other));
                let expected: Vec<&str> = match count(text) < 12 {
                    true => near.map(|other| lines[other].2).collect(),
                    false => vec![text],
                };
                let can_tell = expected.iter().map(|text| count(text)).sum::<usize>() >= 12;
                let (hunk, _) = line_block(&blame, 5 + at as u64).unwrap();
                hunk.original_start + (5 + at as u64 - hunk.start) == *original
                    && block_of(&blame, 5 + at as u64) == some(&expected, can_tell)
            })
    };
    check(20_000, 12, generate, holds);
}
