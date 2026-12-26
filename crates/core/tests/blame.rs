//! `register_core::blame`: what `git blame --porcelain` prints, by hand and generated.

mod support;

use std::collections::BTreeSet;

use register_core::blame::{Blame, Hunk, Unreadable, parse};
use register_core::ids::CommitId;
use support::{Rng, check};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const NONE: &str = "0000000000000000000000000000000000000000";

fn hunk(start: u64, lines: u64, commit: &str, original_start: u64, path: &str) -> Hunk {
    Hunk {
        start,
        lines,
        commit: CommitId::new(commit).filter(|_| commit != NONE),
        original_start,
        original_path: path.into(),
    }
}

/// What Git prints of a commit when it stands there for the first time.
fn headers(subject: &str, path: &str) -> String {
    format!(
        "author A\nauthor-mail <a@example.com>\nauthor-time 1\nauthor-tz +0000\ncommitter C\ncommitter-mail <c@example.com>\ncommitter-time 1\ncommitter-tz +0000\nsummary {subject}\nboundary\nprevious {B} other\nfilename {path}\n"
    )
}

// REQ-QUERY-003
#[test]
fn the_lines_of_a_file_and_their_commits() {
    // A file of six lines: two of one commit, one that is not committed, one of a commit that took it from another file, and
    // two of the first one, which it had at other places.
    let printed = [
        format!("{A} 1 1 2\n"),
        headers("First", "f.txt"),
        "\tone\n".to_string(),
        format!("{A} 2 2\n\ttwo\tof it\r\n"),
        format!("{NONE} 3 3 1\n"),
        headers("Version of f.txt from f.txt", "f.txt"),
        "\t\tfilename x\n".to_string(),
        format!("{B} 7 4 1\n"),
        headers("Second", "\"old \\303\\251 \\\"q\\\"\\t\\\\.txt\""),
        "\t\n".to_string(),
        format!("{A} 9 5 1\n\tfive\n"),
        format!("{A} 4 6 1\n\tsix\n"),
    ]
    .concat();
    let blame = parse(printed.as_bytes()).unwrap();
    let text: [&[u8]; 6] = [
        b"one",
        b"two\tof it\r",
        b"\tfilename x",
        b"",
        b"five",
        b"six",
    ];
    assert_eq!(blame.lines, text);
    assert_eq!(
        blame.hunks,
        [
            hunk(1, 2, A, 1, "f.txt"),
            hunk(3, 1, NONE, 3, "f.txt"),
            hunk(4, 1, B, 7, "old é \"q\"\t\\.txt"),
            hunk(5, 1, A, 9, "f.txt"),
            hunk(6, 1, A, 4, "f.txt"),
        ]
    );
}

// REQ-QUERY-003: an empty file, a part of a file, the longer IDs, and bytes that are no text.
#[test]
fn what_else_git_prints() {
    assert_eq!(parse(b""), Ok(Blame::default()));

    let long = "c".repeat(64);
    let none = "0".repeat(64);
    let printed =
        format!("{long} 5 7 1\nsummary x\nfilename a\n\tx\n{none} 9 9 1\nfilename a\n\ty\n");
    let blame = parse(printed.as_bytes()).unwrap();
    let mut later = hunk(9, 1, NONE, 9, "a");
    assert_eq!(blame.hunks[0], hunk(7, 1, &long, 5, "a"));
    later.commit = None;
    assert_eq!(blame.hunks[1], later);

    // A header line that is not known, however long, and with whatever in it.
    let mut printed = format!("{A} 1 1 1\nsummary ").into_bytes();
    printed.extend(vec![0xff; 1_000_000]);
    printed.extend(b"\nunblamable\n\nnew-header \x00\x1b\nfilename f\xff\n\t\x00\xfe\x1b[2J\n");
    let blame = parse(&printed).unwrap();
    assert_eq!(blame.lines, [b"\x00\xfe\x1b[2J"]);
    assert_eq!(blame.hunks, [hunk(1, 1, A, 1, "f\u{fffd}")]);
}

// REQ-QUERY-003, FORMATS section 8: a hunk is a run of lines of one commit, also when Git prints it in two groups, as it does
// for lines of which it marks only some as ignored. The path of a commit is repeated when it has more than one.
#[test]
fn a_run_of_lines_is_one_hunk() {
    let next = |second: &str| {
        let printed = format!("{A} 3 1 2\nfilename f\n\ta\n{A} 4 2\n\tb\n{second}\tc\n");
        parse(printed.as_bytes()).unwrap().hunks
    };
    let one = [hunk(1, 3, A, 3, "f")];
    assert_eq!(next(&format!("{A} 5 3 1\n")), one);
    assert_eq!(next(&format!("{A} 5 3 1\nfilename f\n")), one);
    let first = hunk(1, 2, A, 3, "f");
    for (second, expected) in [
        (format!("{A} 6 3 1\n"), hunk(3, 1, A, 6, "f")),
        (format!("{A} 5 4 1\n"), hunk(4, 1, A, 5, "f")),
        (format!("{A} 5 3 1\nfilename g\n"), hunk(3, 1, A, 5, "g")),
        (format!("{B} 5 3 1\nfilename f\n"), hunk(3, 1, B, 5, "f")),
        (
            format!("{NONE} 5 3 1\nfilename f\n"),
            hunk(3, 1, NONE, 5, "f"),
        ),
    ] {
        assert_eq!(next(&second), [first.clone(), expected], "{second}");
    }
}

// REQ-QUERY-003: an answer that is not whole or has another form is no answer, and what is said names the line of it.
#[test]
fn an_answer_of_another_form_is_refused() {
    use Unreadable::{CutOff, NoGroup, NoPath, NoPlace};
    let first = format!("{A} 1 1 2\nfilename f\n\ta\n");
    let cases = [
        // Not a line about a commit.
        ("\n".to_string(), NoPlace { line: 1 }),
        ("fatal: no\n".to_string(), NoPlace { line: 1 }),
        ("\ttext\n".to_string(), NoPlace { line: 1 }),
        (format!("{A} 1 1 1 1\n"), NoPlace { line: 1 }),
        (format!("{A} 1\n"), NoPlace { line: 1 }),
        (format!("{A}  1 1 1\n"), NoPlace { line: 1 }),
        (format!("^{} 1 1 1\n", &A[1..]), NoPlace { line: 1 }),
        (format!("{} 1 1 1\n", &A[1..]), NoPlace { line: 1 }),
        (format!("{} 1 1 1\n", A.to_uppercase()), NoPlace { line: 1 }),
        (format!("{} 1 1 1\n", &NONE[1..]), NoPlace { line: 1 }),
        (format!("{A} +1 1 1\n"), NoPlace { line: 1 }),
        (format!("{A} 0 1 1\n"), NoPlace { line: 1 }),
        (format!("{A} 1 0 1\n"), NoPlace { line: 1 }),
        (format!("{A} 1 1 0\n"), NoPlace { line: 1 }),
        (format!("{A} 1 1 -1\n"), NoPlace { line: 1 }),
        (
            format!("{A} 1 1 18446744073709551616\n"),
            NoPlace { line: 1 },
        ),
        (format!("{A} 1 1 1\r\n"), NoPlace { line: 1 }),
        // Numbers that do not go on from those before.
        (format!("{A} 1 1\nfilename f\n\ta\n"), NoGroup { line: 1 }),
        (format!("{first}{A} 2 2 1\n\tb\n"), NoGroup { line: 4 }),
        (format!("{first}{A} 3 2\n\tb\n"), NoGroup { line: 4 }),
        (format!("{first}{A} 2 3\n\tb\n"), NoGroup { line: 4 }),
        (
            format!("{first}{B} 2 2\nfilename f\n\tb\n"),
            NoGroup { line: 4 },
        ),
        (
            format!("{first}{A} 2 2\n\tb\n{A} 3 3\n\tc\n"),
            NoGroup { line: 6 },
        ),
        (
            format!("{first}{A} 2 2\n\tb\n{A} 3 2 1\n\tc\n"),
            NoGroup { line: 6 },
        ),
        (
            format!("{first}{A} 2 2\n\tb\n{A} 3 1 1\n\tc\n"),
            NoGroup { line: 6 },
        ),
        (
            format!("{A} 1 {} 2\nfilename f\n\ta\n", u64::MAX),
            NoGroup { line: 1 },
        ),
        (
            format!("{A} {} 1 2\nfilename f\n\ta\n", u64::MAX),
            NoGroup { line: 1 },
        ),
        // Nobody knows which file the lines were in.
        (format!("{A} 1 1 1\n\ta\n"), NoPath { line: 2 }),
        (format!("{A} 1 1 1\nfilename \n\ta\n"), NoPath { line: 2 }),
        (
            format!("{A} 1 1 1\nfilename \"f\n\ta\n"),
            NoPath { line: 2 },
        ),
        (format!("{A} 1 1 1\nfilename \"\n\ta\n"), NoPath { line: 2 }),
        (
            format!("{A} 1 1 1\nfilename \"\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"a\"b\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"a\\\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"\\x\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"\\12\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"\\400\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        (
            format!("{A} 1 1 1\nfilename \"\\189\"\n\ta\n"),
            NoPath { line: 2 },
        ),
        // Not all of it is there.
        (first.clone(), CutOff),
        (format!("{A} 1 1 1"), CutOff),
        (format!("{A} 1 1 1\n"), CutOff),
        (format!("{A} 1 1 1\nfilename f\n"), CutOff),
        (format!("{A} 1 1 1\nfilename f\n\ta"), CutOff),
    ];
    for (printed, expected) in cases {
        assert_eq!(parse(printed.as_bytes()), Err(expected), "{printed}");
    }
    let said = NoGroup { line: 6 }.to_string();
    assert_eq!(
        said,
        "line 6 has numbers that do not follow from those before"
    );
}

// REQ-QUERY-003: each sign that Git writes in another way in a path with quotes.
#[test]
fn a_path_in_quotes() {
    let path = |quoted: &str| -> String {
        let printed = format!("{A} 1 1 1\nfilename {quoted}\n\tx\n");
        let blame = parse(printed.as_bytes()).unwrap();
        blame.hunks[0].original_path.to_string()
    };
    assert_eq!(
        path(r#""\a\b\t\n\v\f\r\"\\ \001\177\342\202\254""#),
        "\u{7}\u{8}\t\n\u{b}\u{c}\r\"\\ \u{1}\u{7f}€"
    );
    // Without quotes at its start nothing in it is special.
    assert_eq!(path(r#"a\n"b""#), r#"a\n"b""#);
    assert_eq!(path(" "), " ");
    // With core.quotePath=false these stand as they are, also inside quotes.
    assert_eq!(path("é"), "é");
    assert_eq!(path("\"é\\n\""), "é\n");
}

/// Something like the output of Git: usually right, and sometimes not.
fn printed(rng: &mut Rng, size: usize) -> Vec<u8> {
    let mut printed = Vec::new();
    let mut line = 1;
    for _ in 0..rng.below(size) {
        let id = *rng.pick(&[A, B, NONE]);
        let (original, count) = (1 + rng.below(9), 1 + rng.below(3));
        for at in 0..count {
            printed.extend(format!("{id} {} {line}", original + at).bytes());
            if at == 0 {
                printed.extend(format!(" {count}").bytes());
            }
            line += 1;
            printed.push(b'\n');
            if at == 0 {
                let path = *rng.pick(&["f", "\"a\\tb\"", "\"\\303\\251\"", "g h"]);
                printed.extend(format!("summary s\nfilename {path}\n").bytes());
            }
            printed.push(b'\t');
            printed.extend((0..rng.below(4)).map(|_| *rng.pick(b"a\t\0\xff \"\\")));
            printed.push(b'\n');
        }
        line += rng.below(2);
    }
    // One mutation in every second one, so that it stops at each place.
    if rng.below(2) == 0 && !printed.is_empty() {
        let at = rng.below(printed.len());
        match rng.below(3) {
            0 => printed[at] = *rng.pick(b"\n\t 0a9\"\\\xff"),
            1 => drop(printed.remove(at)),
            _ => printed.truncate(at),
        }
    }
    printed
}

/// Whether what is said of an answer fits together: the hunks are in order, do not lie on each other, and have as many lines as
/// there are texts.
fn is_whole(blame: &Blame<'_>) -> bool {
    let mut next = 1;
    let mut count = 0;
    for hunk in &blame.hunks {
        if hunk.start < next || hunk.lines == 0 || hunk.original_start == 0 {
            return false;
        }
        next = hunk.start + hunk.lines;
        count += hunk.lines;
    }
    count == blame.lines.len() as u64
}

// REQ-QUERY-003, REQ-NFR-008: whatever the bytes are, there is an answer that fits together or an error.
#[test]
fn any_bytes_give_an_answer_or_an_error() {
    let holds = |printed: &Vec<u8>| parse(printed).is_ok_and(|blame| is_whole(&blame));
    let holds = |printed: &Vec<u8>| holds(printed) || parse(printed).is_err();
    check(20_000, 12, printed, holds);
    let bytes =
        |rng: &mut Rng, size: usize| -> Vec<u8> { (0..size).map(|_| rng.next() as u8).collect() };
    check(5_000, 300, bytes, holds);
    // Pieces of real lines in any order.
    let id = format!("{A} 1 1 1");
    let pieces: [&[u8]; 9] = [
        id.as_bytes(),
        A.as_bytes(),
        b" 1",
        b" 18446744073709551615",
        b"\n",
        b"\t",
        b"filename ",
        b"\"\\30",
        b"boundary",
    ];
    let shuffled = |rng: &mut Rng, size: usize| -> Vec<u8> {
        (0..size).flat_map(|_| rng.pick(&pieces).to_vec()).collect()
    };
    check(20_000, 20, shuffled, holds);
    // The generator makes whole answers too.
    let whole = (0..500).filter(|seed| {
        let printed = printed(&mut Rng::new(*seed), 8);
        parse(&printed).is_ok_and(|blame| !blame.hunks.is_empty())
    });
    assert!(whole.count() > 100);
}

/// The bytes that the paths of the hunks take in memory: those at one place count once.
fn held(blame: &Blame<'_>) -> usize {
    let paths = blame.hunks.iter().map(|hunk| &hunk.original_path);
    let places: BTreeSet<(*const u8, usize)> =
        paths.map(|path| (path.as_ptr(), path.len())).collect();
    places.iter().map(|(_, length)| length).sum()
}

/// The bytes of the different paths of the hunks.
fn different(blame: &Blame<'_>) -> usize {
    let paths = blame.hunks.iter().map(|hunk| &hunk.original_path[..]);
    let paths: BTreeSet<&str> = paths.collect();
    paths.iter().map(|path| path.len()).sum()
}

// REQ-NFR-008, ARCHITECTURE section 5.7: a name can have any length and stand in any number of hunks. A copy for each hunk would
// take gigabytes for an answer of Git of a few hundred kilobytes.
#[test]
fn a_path_is_held_once() {
    let holds = |printed: &Vec<u8>| {
        let blame = parse(printed).unwrap_or_default();
        held(&blame) <= different(&blame)
    };
    check(20_000, 12, printed, holds);
    // A new line behind each old one, of a file that had a long name. Git says the name once for the commit.
    let name = "n".repeat(10_000);
    let mut answer = String::new();
    for number in 1..=400 {
        let (old, new) = (2 * number - 1, 2 * number);
        let [first, second] = [name.as_str(), "f"].map(|path| match number {
            1 => format!("filename {path}\n"),
            _ => String::new(),
        });
        answer +=
            &format!("{A} {number} {old} 1\n{first}\told\n{B} {new} {new} 1\n{second}\tnew\n");
    }
    let blame = parse(answer.as_bytes()).unwrap();
    assert_eq!(blame.hunks.len(), 800);
    assert_eq!(held(&blame), name.len() + 1);
    // The same path in many commits is one, and in quotes too.
    let answer: String = (1..=9)
        .map(|number| {
            format!(
                "{} 1 {number} 1\nfilename \"a\\tb\"\n\tx\n",
                number.to_string().repeat(40)
            )
        })
        .collect();
    let blame = parse(answer.as_bytes()).unwrap();
    assert_eq!((blame.hunks.len(), held(&blame)), (9, 3));
}

// REQ-QUERY-003: every way to cut an answer off is noticed, but for the ends of its groups.
#[test]
fn an_answer_that_ends_early_is_noticed() {
    let mut whole = Vec::new();
    for (line, id) in [(1, A), (2, B), (3, A)] {
        whole.extend(format!("{id} 1 {line} 1\nfilename f\n\ttext\n").bytes());
    }
    let ends: Vec<usize> = (0..=whole.len())
        .filter(|end| parse(&whole[..*end]).is_ok())
        .collect();
    let group = whole.len() / 3;
    assert_eq!(ends, [0, group, 2 * group, 3 * group]);
}
