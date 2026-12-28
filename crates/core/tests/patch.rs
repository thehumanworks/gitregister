//! `register_core::patch`: the lines that commits add, read from what `git diff-tree -p` prints (REQ-QUERY-007, REQ-NFR-008).

mod support;

use register_core::ids::CommitId;
use register_core::patch::{Added, MOST_RUNS, read};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// The runs of a file as the first line, the last one, and the bytes with their line ends.
type Runs = Vec<(u64, u64, Vec<u8>)>;

/// What was read of a file. Its hashes have to be those of the bytes, which `open` says: whether the last line has no end.
fn seen(file: &Added<'_>, open: Option<usize>) -> (Vec<u8>, Runs) {
    let runs = file.runs.iter().enumerate().map(|(at, run)| {
        let mut bytes = Vec::new();
        for line in run.lines() {
            bytes.extend_from_slice(line);
            bytes.push(b'\n');
        }
        if open == Some(at) {
            bytes.pop();
        }
        assert_eq!(run.hash(), hex_digest(&bytes));
        assert_eq!(run.lines().count() as u64, run.end() - run.start() + 1);
        (run.start(), run.end(), bytes)
    });
    (file.path.clone(), runs.collect())
}

fn run(start: u64, end: u64, text: &str) -> (u64, u64, Vec<u8>) {
    (start, end, text.as_bytes().to_vec())
}

// REQ-QUERY-007, FORMATS section 9 (`files`, `ranges`): what Git prints for each kind of change. Each patch was printed by Git
// 2.56.1 in the form that `export` asks for.
#[test]
fn every_kind_of_change() {
    let printed = format!(
        "{A}
diff --git a/a b/a
index 4cb29ea..773a2ca 100644
--- a/a
+++ b/a
@@ -2 +2 @@ one
-two
+2
@@ -3,0 +4,2 @@ three
++++ b/evil
+@@ -1 +1 @@
diff --git a/bin b/bin
index badc806..29a070e 100644
Binary files a/bin and b/bin differ
diff --git a/d/with space b/d/moved
similarity index 100%
rename from d/with space
rename to d/moved
diff --git a/gone b/gone
deleted file mode 100644
index 773a2ca..0000000
--- a/gone
+++ /dev/null
@@ -1,2 +0,0 @@
-one
--- a/x
diff --git a/mode b/mode
old mode 100644
new mode 100755
diff --git a/less b/less
index 1111111..2222222 100644
--- a/less
+++ b/less
@@ -3 +2,0 @@
-gone
{B}
diff --git a/with space b/with space
new file mode 100644
index 0000000..6ad2fe8
--- /dev/null
+++ b/with space\t
@@ -0,0 +1,2 @@
+x\ty\r
+no end
\\ No newline at end of file
diff --git \"a/tab\\there \\\"q\\\" \\303\\251\\\\\" \"b/tab\\there \\\"q\\\" \\303\\251\\\\\"
new file mode 100644
index 0000000..bca70f3
--- /dev/null
+++ \"b/tab\\there \\\"q\\\" \\303\\251\\\\\"\t
@@ -0,0 +1 @@
+
diff --git a/end b/end
index 1111111..2222222 100644
--- a/end
+++ b/end
@@ -9 +9 @@
-last
\\ No newline at end of file
+last
diff --git a/a b/a
new file mode 160000
index 0000000..9450a9c
--- /dev/null
+++ b/a
@@ -0,0 +1 @@
+Subproject commit 9450a9c845bd77ae1ed678d7c5502de52fb7f308
diff --git a/sub b/sub
index 9450a9c..1111111 160000
--- a/sub
+++ b/sub
@@ -1 +1 @@
-Subproject commit 9450a9c845bd77ae1ed678d7c5502de52fb7f308
+Subproject commit 1111111111111111111111111111111111111111
"
    );
    let changed = read(printed.as_bytes()).unwrap();
    let commits: Vec<&str> = changed.iter().map(|one| one.commit.as_str()).collect();
    assert_eq!(commits, [A, B]);
    let [first, second] = &changed[..] else {
        unreachable!()
    };
    // Only one of these has lines that were added.
    assert_eq!(first.files.len(), 1);
    assert_eq!(
        seen(&first.files[0], None),
        (
            b"a".to_vec(),
            vec![run(2, 2, "2\n"), run(4, 5, "+++ b/evil\n@@ -1 +1 @@\n")]
        )
    );
    assert_eq!(second.files.len(), 3);
    assert_eq!(
        seen(&second.files[0], Some(0)),
        (b"with space".to_vec(), vec![run(1, 2, "x\ty\r\nno end")])
    );
    assert_eq!(
        seen(&second.files[1], None),
        ("tab\there \"q\" é\\".into(), vec![run(1, 1, "\n")])
    );
    assert_eq!(
        seen(&second.files[2], None),
        (b"end".to_vec(), vec![run(9, 9, "last\n")])
    );
}

// REQ-NFR-008: what is no patch is refused, and is never read as less than it is.
#[test]
fn what_is_no_patch_is_refused() {
    let start = format!("{A}\ndiff --git a/f b/f\n--- a/f\n+++ b/f\n");
    let whole = format!("{start}@@ -1 +1 @@\n-x\n+y\n");
    assert_eq!(read(whole.as_bytes()).unwrap().len(), 1);
    assert_eq!(read(b""), Ok(Vec::new()));
    for (wrong, line) in [
        // Cut off: in the middle of a line, before a line, and before the second of two.
        (whole[..whole.len() - 1].to_string(), 7),
        (whole[..whole.len() - 3].to_string(), 7),
        (format!("{start}@@ -1 +1,2 @@\n-x\n+y\n"), 8),
        // Without a commit, a file or a path.
        (whole.split_once('\n').unwrap().1.to_string(), 1),
        (format!("{A}\n@@ -1 +1 @@\n-x\n+y\n"), 2),
        (format!("{A}\ndiff --git a/f b/f\n@@ -1 +1 @@\n-x\n+y\n"), 3),
        (
            format!("{A}\ndiff --git a/f b/f\n+++ f\n@@ -1 +1 @@\n-x\n+y\n"),
            3,
        ),
        (format!("{A}\ndiff --git a/f b/f\n+++ b/\n"), 3),
        (format!("{A}\ndiff --git a/f b/f\n+++ \"b/f\n"), 3),
        (format!("{A}\ndiff --git a/f b/f\n+++ \"b/\\q\"\n"), 3),
        (format!("{A}\ndiff --git a/f b/f\n+++ \"b/\\400\"\n"), 3),
        (format!("{A}\ndiff --git a/f b/f\n+++ \"b/\\+12\"\n"), 3),
        (format!("{A}\ndiff --git a/f b/f\n+++ \"b/\\\"\n"), 3),
        // Numbers that are none, too large, or not those of the lines.
        (format!("{start}@@ -1 +x @@\n-x\n+y\n"), 5),
        (format!("{start}@@ -1 ++1 @@\n-x\n+y\n"), 5),
        (format!("{start}@@ -1 +1\n-x\n+y\n"), 5),
        (format!("{start}@@ -1 +0 @@\n-x\n+y\n"), 5),
        (
            format!("{start}@@ -1 +18446744073709551615,2 @@\n-x\n+y\n+z\n"),
            5,
        ),
        (format!("{start}@@ -1 +1 @@\n-x\n-z\n+y\n"), 7),
        (format!("{start}@@ -1 +1 @@\n+y\n+z\n"), 6),
        // A file that is gone has no lines.
        (
            format!("{A}\ndiff --git a/f b/f\n+++ /dev/null\n@@ -1 +1 @@\n-x\n+y\n"),
            4,
        ),
        // Not in the order of the file.
        (format!("{start}@@ -1,0 +5 @@\n+x\n@@ -9,0 +5 @@\n+y\n"), 7),
        // The line of a header where none stands: before a file, and behind the lines of one.
        (format!("{A}\n+++ b/f\n@@ -1 +1 @@\n-x\n+y\n"), 2),
        (format!("{whole}+++ b/g\n@@ -3 +3 @@\n-x\n+y\n"), 8),
        // Something else.
        (format!("{A}\nnonsense\n"), 2),
        (format!("{start}@@ -1 +1 @@\n-x\nnonsense\n"), 7),
    ] {
        let error = read(wrong.as_bytes()).unwrap_err();
        assert_eq!(error.line, line, "{wrong}");
        assert!(error.to_string().contains(&line.to_string()));
    }
}

/// A file of a generated commit: its path, and its runs with whether the last one ends without a line feed.
#[derive(Debug, Clone)]
struct Made {
    path: Vec<u8>,
    runs: Runs,
    is_open: bool,
}

/// A path as Git writes it behind `b/`: in the quotes of C when it has a special sign, and with a tab when it has a blank.
fn written(path: &[u8]) -> Vec<u8> {
    let is_plain = |byte: &u8| (b' '..0x7f).contains(byte) && !b"\"\\".contains(byte);
    let mut out = Vec::new();
    if path.iter().all(is_plain) {
        out.extend_from_slice(b"b/");
        out.extend_from_slice(path);
    } else {
        out.extend_from_slice(b"\"b/");
        for byte in path {
            match byte {
                b'\t' => out.extend_from_slice(b"\\t"),
                b'\n' => out.extend_from_slice(b"\\n"),
                b'"' | b'\\' => out.extend_from_slice(&[b'\\', *byte]),
                byte if is_plain(byte) => out.push(*byte),
                byte => out.extend_from_slice(format!("\\{byte:03o}").as_bytes()),
            }
        }
        out.push(b'"');
    }
    if path.contains(&b' ') {
        out.push(b'\t');
    }
    out
}

const LINES: [&[u8]; 12] = [
    b"",
    b"x",
    b"+",
    b"-",
    b"--- a/x",
    b"++ b/x",
    b"@@ -1 +1 @@",
    b"\\ No newline at end of file",
    b"diff --git a/x b/x",
    b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    b"\xff\r",
    b" ",
];

fn any_commits(rng: &mut Rng, size: usize) -> Vec<Vec<Made>> {
    let file = |rng: &mut Rng, number: usize| {
        let signs: [&[u8]; 8] = [b"a", b" ", b"/", b"\"", b"\\", b"\n", b"\t", b"\xc3"];
        let mut path = format!("{number}").into_bytes();
        (0..rng.below(6)).for_each(|_| path.extend_from_slice(rng.pick(&signs)));
        let mut free = 1;
        let runs = (0..rng.below(4)).map(|_| {
            let start = free + rng.below(3) as u64 + u64::from(free > 1);
            let count = 1 + rng.below(3) as u64;
            free = start + count;
            let mut text = Vec::new();
            for _ in 0..count {
                text.extend_from_slice(rng.pick(&LINES));
                text.push(b'\n');
            }
            (start, start + count - 1, text)
        });
        let mut runs: Runs = runs.collect();
        let is_open = rng.below(3) == 0 && !runs.is_empty();
        if is_open {
            runs.last_mut().unwrap().2.pop();
        }
        Made {
            path,
            runs,
            is_open,
        }
    };
    let commit = |rng: &mut Rng| (0..rng.below(4)).map(|number| file(rng, number)).collect();
    (0..size).map(|_| commit(rng)).collect()
}

/// The patches of these commits as Git prints them, with lines that were taken away and other headers in between.
fn printed(commits: &[Vec<Made>], rng: &mut Rng) -> Vec<u8> {
    let mut out = Vec::new();
    for files in commits {
        out.extend_from_slice(format!("{A}\n").as_bytes());
        for file in files {
            out.extend_from_slice(b"diff --git a/x b/x\nold mode 100644\nnew mode 100755\n");
            if file.runs.is_empty() {
                continue;
            }
            out.extend_from_slice(
                b"similarity index 90%\nrename from x\nrename to y\nindex 1..2\n--- a/x\n+++ ",
            );
            out.extend_from_slice(&written(&file.path));
            out.push(b'\n');
            let last = file.runs.len() - 1;
            for (at, (start, end, text)) in file.runs.iter().enumerate() {
                let removed = rng.below(3);
                let old = if removed == 1 {
                    "7".to_string()
                } else {
                    format!("7,{removed}")
                };
                let count = end - start + 1;
                let new = if count == 1 {
                    start.to_string()
                } else {
                    format!("{start},{count}")
                };
                out.extend_from_slice(format!("@@ -{old} +{new} @@ + b/x @@\n").as_bytes());
                for _ in 0..removed {
                    out.push(b'-');
                    out.extend_from_slice(rng.pick(&LINES));
                    out.push(b'\n');
                }
                if removed > 0 && at == last {
                    out.extend_from_slice(b"\\ No newline at end of file\n");
                }
                let is_open = file.is_open && at == last;
                let text = if is_open {
                    &text[..]
                } else {
                    &text[..text.len() - 1]
                };
                for line in text.split(|byte| *byte == b'\n') {
                    out.push(b'+');
                    out.extend_from_slice(line);
                    out.push(b'\n');
                }
                if is_open {
                    out.extend_from_slice(b"\\ No newline at end of file\n");
                }
            }
        }
    }
    out
}

// REQ-QUERY-007: every patch gives back the lines that it was made from.
#[test]
fn any_patch_gives_its_lines() {
    check(20_000, 4, any_commits, |commits| {
        let printed = printed(commits, &mut Rng::new(commits.len() as u64));
        let changed = read(&printed).unwrap();
        changed.len() == commits.len()
            && changed.iter().zip(commits).all(|(changed, files)| {
                let files: Vec<&Made> = files.iter().filter(|one| !one.runs.is_empty()).collect();
                changed.files.len() == files.len()
                    && changed.files.iter().zip(files).all(|(file, made)| {
                        let open = made.is_open.then_some(made.runs.len() - 1);
                        seen(file, open) == (made.path.clone(), made.runs.clone())
                    })
            })
    });
}

// REQ-NFR-008: no bytes make it panic, and what it gives of any bytes keeps its promises: runs in order, each with its lines.
#[test]
fn any_bytes_are_read_or_refused() {
    let any = |rng: &mut Rng, size: usize| -> Vec<u8> {
        let commits = any_commits(rng, 1 + size / 20);
        let mut bytes = printed(&commits, rng);
        for _ in 0..rng.below(4) {
            let at = rng.below(bytes.len() + 1);
            match rng.below(4) {
                0 => bytes.truncate(at),
                1 => bytes.insert(at, rng.below(256) as u8),
                2 if at < bytes.len() => bytes[at] = *rng.pick(b"0123456789+-@ \n\\\"\t,"),
                _ => {
                    let part = [
                        b"@@ -1 +1 @@\n".as_slice(),
                        b"+x\n",
                        b"99999999999999999999",
                    ];
                    let part = *rng.pick(&part);
                    bytes.splice(at..at, part.iter().copied());
                }
            }
        }
        bytes
    };
    check(40_000, 60, any, |bytes| {
        let Ok(changed) = read(bytes) else {
            return true;
        };
        let mut files = changed.iter().flat_map(|one| &one.files);
        files.all(|file| {
            let mut free = 1;
            let mut runs = file.runs.iter();
            let are_whole = runs.all(|run| {
                let is_next = run.start() >= free && run.end() >= run.start();
                free = run.end().saturating_add(1);
                is_next && run.lines().count() as u64 == run.end() - run.start() + 1
            });
            !file.path.is_empty() && !file.runs.is_empty() && are_whole
        })
    });
    // Bytes without any shape.
    let noise = |rng: &mut Rng, size: usize| -> Vec<u8> {
        (0..size).map(|_| rng.below(256) as u8).collect()
    };
    check(5_000, 200, noise, |bytes| {
        read(bytes).is_ok_and(|changed| changed.is_empty()) || read(bytes).is_err()
    });
}

// REQ-NFR-008: a patch of short lines does not fill the memory with what is kept of each.
#[test]
fn a_patch_has_a_most_of_runs() {
    let of = |runs: usize| {
        let hunks = (0..runs).map(|at| format!("@@ -0,0 +{} @@\n+\n", 2 * at + 1));
        let start = format!("{A}\ndiff --git a/f b/f\n+++ b/f\n");
        start + &hunks.collect::<String>()
    };
    let most = of(MOST_RUNS);
    assert_eq!(
        read(most.as_bytes()).unwrap()[0].files[0].runs.len(),
        MOST_RUNS
    );
    let error = read(of(MOST_RUNS + 1).as_bytes()).unwrap_err();
    assert_eq!(error.line, 2 * MOST_RUNS as u64 + 5);
}

// FORMATS section 2: a commit has 40 digits or 64.
#[test]
fn the_commit_of_a_patch() {
    for id in [A, B] {
        let patch = format!("{id}\ndiff --git a/f b/f\n+++ b/f\n@@ -0,0 +1 @@\n+x\n");
        assert_eq!(
            read(patch.as_bytes()).unwrap()[0].commit,
            CommitId::new(id).unwrap()
        );
    }
}
