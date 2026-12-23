//! The files of one Codex thread, put in order and joined.

mod support;

use std::cell::Cell;

use register_adapters::{CodexPart, CodexPartsError, Limits, codex_join, codex_order};
use support::{Rng, check, ensure};

const THREAD: &str = "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e";
const LIMITS: Limits = Limits::TRANSCRIPT;

/// The bytes of a file of a thread that begins at a second, with more lines.
fn file(thread: &str, second: usize, rest: &str) -> String {
    let first = format!(
        r#"{{"type":"session_meta","payload":{{"id":"{thread}","timestamp":"2026-11-03T08:00:{second:02}.500Z"}}}}"#
    );
    format!("{first}\n{rest}")
}

/// The name of a file that goes on with the thread, or of the first.
fn name(other: Option<&str>, end: &str) -> String {
    let other = other.map(|other| format!("_{other}")).unwrap_or_default();
    format!("rollout-2026-11-03T08-00-00-{THREAD}{other}{end}")
}

/// The joined bytes of these files.
fn joined(files: &[(String, String)]) -> Result<String, CodexPartsError> {
    let parts: Vec<CodexPart> = files
        .iter()
        .map(|(name, bytes)| CodexPart {
            name,
            bytes: bytes.as_bytes(),
        })
        .collect();
    let bytes = codex_join(&codex_order(THREAD, &parts, LIMITS)?);
    Ok(String::from_utf8(bytes).unwrap())
}

fn first(second: usize, rest: &str) -> (String, String) {
    (name(None, ".jsonl"), file(THREAD, second, rest))
}

fn later(other: &str, second: usize, rest: &str) -> (String, String) {
    (name(Some(other), ".jsonl"), file(THREAD, second, rest))
}

fn packed((name, bytes): (String, String)) -> (String, String) {
    (name + ".zst", bytes)
}

// REQ-CAPTURE-002
#[test]
fn the_files_are_joined_by_the_time_that_each_begins() {
    let [a, b, c] = [first(1, "a\n"), later("z", 2, "b\n"), later("y", 3, "c\n")];
    let expected = [&a, &b, &c].map(|part| part.1.as_str()).concat();
    let files = [c.clone(), a.clone(), b.clone()];
    assert!(joined(&files).as_deref() == Ok(&expected));
    // The compressed ones are given unpacked.
    let files = [packed(b.clone()), c.clone(), packed(a.clone())];
    assert!(joined(&files).as_deref() == Ok(&expected));
    // A line that is not ended would run into the next file. The last file stays as it is.
    let open = [first(1, "a"), later("z", 2, "b")];
    let [x, y] = [&open[0].1, &open[1].1];
    assert!(joined(&open) == Ok(format!("{x}\n{y}")));
    assert!(joined(&open[..1]).as_ref() == Ok(x));
}

// REQ-CAPTURE-002: while the program compresses a file it is there twice. The one that is not can have more.
#[test]
fn of_a_file_in_both_forms_the_unpacked_one_is_taken() {
    let (plain, old) = (later("z", 2, "b\nmore\n"), later("z", 2, "b\n"));
    let expected = first(1, "").1 + &plain.1;
    for old in [old, (plain.0.clone(), "\u{0}".to_string())] {
        let files = [first(1, ""), packed(old), plain.clone()];
        assert!(joined(&files).as_deref() == Ok(&expected));
        let files = [plain.clone(), first(1, ""), files[1].clone()];
        assert!(joined(&files).as_deref() == Ok(&expected));
    }
}

// REQ-CAPTURE-002: a copy adds nothing, and files that begin at the same time have no order.
#[test]
fn two_files_of_one_time_are_one_or_none() {
    let a = first(1, "a\n");
    let b = later("z", 2, "b\n");
    let copy = later("y", 2, "b\n");
    let expected = [a.1.as_str(), &b.1].concat();
    assert!(joined(&[copy, b.clone(), a.clone()]).as_deref() == Ok(&expected));
    let other = later("y", 2, "c\n");
    let error = CodexPartsError::SameTime(1, 2);
    assert_eq!(joined(&[a.clone(), b.clone(), other.clone()]), Err(error));
    let error = CodexPartsError::SameTime(0, 1);
    assert_eq!(joined(&[other, b, a]), Err(error));
}

// REQ-CAPTURE-002: what does not belong together is not joined, and the reason names the file.
#[test]
fn files_that_are_not_one_thread_are_refused() {
    use CodexPartsError::{NoFirst, NoTime, OtherThread};
    let a = first(1, "a\n");
    let b = later("z", 2, "b\n");
    let with = |name: &str, bytes: &str| (name.to_string(), bytes.to_string());
    let renamed = |from: &str, to: &str| with(&b.0.replace(from, to), &b.1);
    let timeless = with(&b.0, &b.1.replace("timestamp", "time"));
    let odd_time = with(&b.0, &b.1.replace("2026-11-03", "yesterday"));
    for (files, expected) in [
        (vec![], NoFirst),
        (vec![b.clone()], NoFirst),
        (
            vec![a.clone(), with(&b.0, &file("other", 2, ""))],
            OtherThread(1),
        ),
        (
            vec![with(&a.0, &file("other", 1, "")), b.clone()],
            OtherThread(0),
        ),
        (vec![a.clone(), with(&b.0, "")], OtherThread(1)),
        (vec![a.clone(), with(&b.0, "no JSON\n")], OtherThread(1)),
        (vec![a.clone(), renamed(THREAD, "other")], OtherThread(1)),
        (
            vec![a.clone(), renamed("rollout-", "copy-")],
            OtherThread(1),
        ),
        (vec![a.clone(), renamed(".jsonl", ".json")], OtherThread(1)),
        (
            vec![a.clone(), renamed(".jsonl", ".jsonl.gz")],
            OtherThread(1),
        ),
        (vec![a.clone(), timeless.clone()], NoTime(1)),
        (vec![odd_time, a.clone()], NoTime(0)),
        // The first of these reasons that holds, whatever the order.
        (vec![timeless.clone(), with(&b.0, "")], OtherThread(1)),
        (vec![timeless], NoFirst),
    ] {
        assert_eq!(joined(&files), Err(expected));
    }
    // One file needs no order.
    let alone = with(&a.0, &a.1.replace("timestamp", "time"));
    assert!(joined(std::slice::from_ref(&alone)).as_ref() == Ok(&alone.1));
    for error in [
        NoFirst,
        NoTime(0),
        OtherThread(0),
        CodexPartsError::SameTime(0, 1),
    ] {
        assert!(error.to_string().contains("Codex thread"));
    }
}

// REQ-NFR-006
#[test]
fn debug_output_shows_no_content() {
    let part = CodexPart {
        name: "SENTINEL",
        bytes: b"SENTINEL",
    };
    assert_eq!(format!("{part:?}"), "CodexPart { bytes: 8, .. }");
}

/// Files of the thread with other times and lines, some without a line feed at the end, some compressed.
fn files(rng: &mut Rng, size: usize) -> Vec<(String, String)> {
    let count = 1 + rng.below(size.min(8));
    let mut files = Vec::new();
    for index in 0..count {
        let lines = "{}\n".repeat(rng.below(4)) + rng.pick(&["", "{}", "{\"a\":"]);
        // Now and then two that begin together, with the same lines or others.
        let second = if rng.one_in(6) { index / 2 } else { index };
        let part = match index {
            0 => first(second, &lines),
            _ => later(&format!("o{index}"), second, &lines),
        };
        if rng.one_in(4) {
            let shorter = (part.0.clone(), file(THREAD, second, ""));
            files.push(packed(shorter));
        }
        let is_there = files.iter().any(|(name, _)| name.starts_with(&part.0));
        let is_packed = !is_there && rng.one_in(3);
        files.push(if is_packed { packed(part) } else { part });
    }
    files
}

// REQ-CAPTURE-002: a directory is listed in any order.
#[test]
fn joining_does_not_depend_on_the_order_of_the_files() {
    let refused = Cell::new(0);
    check(3_000, 8, |rng, size| {
        let files = files(rng, size);
        let mut mixed = files.clone();
        for end in (1..mixed.len()).rev() {
            mixed.swap(end, rng.below(end + 1));
        }
        let kind = |error: CodexPartsError| std::mem::discriminant(&error);
        let (a, b) = (joined(&files), joined(&mixed));
        refused.set(refused.get() + usize::from(a.is_err()));
        ensure(a.map_err(kind) == b.map_err(kind), "the bytes differ")
    });
    let refused = refused.get();
    assert!((50..1_500).contains(&refused), "{refused}");
}

// REQ-CAPTURE-002, REQ-CAPTURE-005: so a later capture continues the one before it.
#[test]
fn a_last_file_that_grows_adds_to_the_end() {
    check(3_000, 8, |rng, size| {
        let mut files: Vec<_> = (0..1 + rng.below(size))
            .map(|index| match index {
                0 => first(0, rng.pick(&["", "{}", "{}\n"])),
                _ => later(&format!("o{index}"), index, rng.pick(&["", "{}", "{}\n"])),
            })
            .collect();
        let before = joined(&files).map_err(|_| "refused")?;
        let more = *rng.pick(&["\n", "{}\n", "x"]);
        files.last_mut().unwrap().1 += more;
        let after = joined(&files).map_err(|_| "refused")?;
        ensure(after == before + more, "more than the end changed")
    });
}

// REQ-NFR-008
#[test]
fn no_files_make_it_panic() {
    check(5_000, 8, |rng, size| {
        let mut files = files(rng, size);
        for (name, bytes) in &mut files {
            for text in [name, bytes] {
                if rng.one_in(3) {
                    let mut cut = rng.below(text.len() + 1);
                    while !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    text.replace_range(cut.., rng.pick(&["", "_", ".zst", "é", "\n"]));
                }
            }
        }
        let _ = joined(&files);
        Ok(())
    });
}
