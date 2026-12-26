//! Reads what `diff-tree` prints for [`super::compare`].

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::CommitId;

/// The mode of a commit of another repository. That is no object of this one.
const MODE_SUBMODULE: &[u8] = b"160000";

/// The paths of files, which can be any bytes.
pub type Paths = BTreeSet<Vec<u8>>;

/// What a commit changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub paths: Paths,
    /// The objects of the files, before and after.
    pub files: BTreeSet<String>,
}

/// Reads what the first of the two commands prints: a commit ID, then for each file `:<modes, objects and status>` and the
/// path, each with a zero byte after it. A merge and a commit that changes nothing are not in it.
pub fn changes(printed: &[u8]) -> Option<Vec<(CommitId, Change)>> {
    let mut found: Vec<(CommitId, Change)> = Vec::new();
    let mut rest = printed;
    let mut next = || {
        let end = rest.iter().position(|byte| *byte == 0)?;
        let (part, after) = rest.split_at(end);
        rest = after.get(1..)?;
        Some(part)
    };
    while let Some(part) = next() {
        let Some(entry) = part.strip_prefix(b":") else {
            let id = CommitId::new(std::str::from_utf8(part).ok()?)?;
            let (paths, files) = (BTreeSet::new(), BTreeSet::new());
            found.push((id, Change { paths, files }));
            continue;
        };
        let (_, change) = found.last_mut()?;
        change.paths.insert(next()?.to_vec());
        let words: Vec<&[u8]> = entry.split(|byte| *byte == b' ').collect();
        let [old_mode, new_mode, old, new, _] = words[..] else {
            return None;
        };
        for (mode, id) in [(old_mode, old), (new_mode, new)] {
            let id = std::str::from_utf8(id).ok()?;
            CommitId::new(id)?;
            // Zeros stand for no file.
            if mode != MODE_SUBMODULE && id.bytes().any(|digit| digit != b'0') {
                change.files.insert(id.to_string());
            }
        }
    }
    rest.is_empty().then_some(found)
}

/// How Git says, in the place of the lines of a file, that it is no text: `Binary files a/x and b/x differ`.
const NO_TEXT: &[u8] = b"Binary files ";

/// Reads what the second of the two commands prints, a line with the ID of each commit and its patch, and gives those of
/// `ids` that change a file that Git does not show as text. A line of a file has a sign before it, and a name with a line end
/// is quoted, so nothing of the user's can look like either.
pub fn without_text(printed: &[u8], ids: &[CommitId]) -> BTreeSet<CommitId> {
    let ids: BTreeSet<&[u8]> = ids.iter().map(|id| id.as_str().as_bytes()).collect();
    let mut found = BTreeSet::new();
    let mut commit = None;
    for line in printed.split(|byte| *byte == b'\n') {
        if ids.contains(line) {
            commit = Some(line);
        } else if line.starts_with(NO_TEXT) {
            let id = commit.and_then(|id| CommitId::new(std::str::from_utf8(id).ok()?));
            found.extend(id);
        }
    }
    found
}

/// How far Git came before it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    /// How many of the commits it has answered for.
    pub done: usize,
    /// How many bytes are about these.
    pub bytes: usize,
    /// Whether the next commit is known to be the one on which it failed.
    pub is_next: bool,
}

/// Reads how far the first of the two commands came with `ids`. It prints the ID of a commit when it has read all that it
/// changes, so the last one is done. It fails on one of those after that, of which the first ones can be commits that change
/// nothing: they are not printed.
pub fn reached_in_changes(printed: &[u8], ids: &[CommitId]) -> Reached {
    let last = changes(printed).and_then(|found| Some(found.last()?.0.clone()));
    let place = last.and_then(|last| ids.iter().position(|id| *id == last));
    let done = place.map_or(0, |place| place.saturating_add(1));
    Reached {
        done,
        bytes: if done == 0 { 0 } else { printed.len() },
        is_next: done.saturating_add(1) == ids.len(),
    }
}

/// Reads how far the second command came. It prints the ID of a commit and then its patch, so it failed on the last one.
pub fn reached_in_patches(printed: &[u8], ids: &[CommitId]) -> Reached {
    let places = ids.iter().enumerate();
    let places: BTreeMap<&[u8], usize> = places
        .map(|(at, id)| (id.as_str().as_bytes(), at))
        .collect();
    let mut bytes: usize = 0;
    let mut last = None;
    for line in printed.split_inclusive(|byte| *byte == b'\n') {
        if let Some(done) = line.strip_suffix(b"\n").and_then(|line| places.get(line)) {
            last = Some((*done, bytes));
        }
        bytes = bytes.saturating_add(line.len());
    }
    let (done, bytes) = last.unwrap_or_default();
    Reached {
        done,
        bytes,
        is_next: last.is_some() || ids.len() == 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(digit: &str) -> String {
        digit.repeat(40)
    }

    // REQ-LINEAGE-003: what `git diff-tree -z` prints. A path can have anything but a zero byte, a new file has no object before,
    // and a commit of a submodule is no object of this repository.
    #[test]
    fn the_changes_are_read_whole_or_not_at_all() {
        let (a, b, zero) = (id("a"), id("b"), id("0"));
        let [one, two, three] = ["1", "2", "3"].map(id);
        let printed = format!(
            "{a}\0:100644 100755 {one} {two} M\0x\ny\0:000000 100644 {zero} {three} A\0:z\0{b}\0:160000 160000 {one} {two} M\0sub\0"
        );
        let found = changes(printed.as_bytes()).unwrap();
        let expected = [
            (&a, vec![":z", "x\ny"], vec![&one, &two, &three]),
            (&b, vec!["sub"], vec![]),
        ];
        assert_eq!(found.len(), 2);
        for ((commit, change), (id, paths, files)) in found.iter().zip(expected) {
            assert_eq!(commit.as_str(), id);
            let paths = paths.iter().map(|path| path.as_bytes().to_vec());
            assert_eq!(change.paths, paths.collect());
            assert_eq!(change.files, files.into_iter().cloned().collect());
        }
        assert_eq!(changes(b""), Some(Vec::new()));
        // A path that is not UTF-8 is a path.
        let printed = [
            format!("{a}\0:100644 100644 {one} {two} M\0").as_bytes(),
            b"\xff\0",
        ]
        .concat();
        let found = changes(&printed).unwrap();
        assert!(found[0].1.paths.contains(&b"\xff"[..]));
    }

    // REQ-NFR-009, ARCHITECTURE section 5.7: Git fails on a commit after it has printed all before that.
    #[test]
    fn what_git_printed_says_how_far_it_came() {
        let ids = ["a", "b", "c", "d"].map(|digit| CommitId::new(&id(digit)).unwrap());
        let reached = |done, bytes, is_next| Reached {
            done,
            bytes,
            is_next,
        };
        let [a, b, c, d] = ["a", "b", "c", "d"].map(id);
        let one = id("1");
        let file = format!("\0:100644 100644 {one} {one} M\0{d}\0");
        let (first, two) = (format!("{a}{file}"), format!("{a}{file}{b}{file}"));
        let three = format!("{two}{c}{file}");
        for (printed, expected) in [
            ("", reached(0, 0, false)),
            (first.as_str(), reached(1, first.len(), false)),
            (&two, reached(2, two.len(), false)),
            // There is one left, so it is that one.
            (&three, reached(3, three.len(), true)),
            // What cannot be read says nothing.
            (&two[1..], reached(0, 0, false)),
            (&two[..two.len() - 1], reached(0, 0, false)),
        ] {
            assert_eq!(reached_in_changes(printed.as_bytes(), &ids), expected);
        }
        assert!(reached_in_changes(b"", &ids[..1]).is_next);

        // An ID in a file has a sign before it, and what follows the last ID is of the commit on which Git failed.
        let patch = format!("diff --git a/x b/x\n@@ -1 +1 @@\n-{c}\n+{d}\n {d}\n");
        let (first, two) = (format!("{a}\n{patch}"), format!("{a}\n{patch}{b}\n"));
        let more = format!("{two}{patch}");
        for (printed, expected) in [
            ("", reached(0, 0, false)),
            (first.as_str(), reached(0, 0, true)),
            (&two, reached(1, first.len(), true)),
            (&more, reached(1, first.len(), true)),
            (&more[..more.len() - 1], reached(1, first.len(), true)),
            (&two[..two.len() - 1], reached(0, 0, true)),
        ] {
            assert_eq!(reached_in_patches(printed.as_bytes(), &ids), expected);
        }
        assert!(reached_in_patches(b"", &ids[..1]).is_next);
    }

    // REQ-LINEAGE-003: what `git diff-tree -p` prints. The words can stand in a file too, and in its name.
    #[test]
    fn only_git_says_that_a_file_is_no_text() {
        const WORDS: &str = "Binary files a/x and b/x differ";
        let [a, b, c, d] = ["a", "b", "c", "d"].map(id);
        let text = format!(
            "diff --git a/{WORDS} b/{WORDS}\nindex 1..2 100644\n--- a/{WORDS}\n+++ b/{WORDS}\n@@ -1,3 +1,2 @@ {WORDS}\n {WORDS}\n-{WORDS}\n-{c}\n+{WORDS}\n\\ No newline at end of file\n"
        );
        let other = format!("diff --git a/x b/x\nindex 1..2 100644\n{WORDS}\n");
        let printed = format!("{a}\n{text}{b}\n{text}{other}{text}{c}\n{other}{d}\n{text}");
        let ids = [&a, &b, &c, &d].map(|id| CommitId::new(id).unwrap());
        let found = without_text(printed.as_bytes(), &ids);
        assert_eq!(Vec::from_iter(&found), [&ids[1], &ids[2]]);
        // One that was not asked for is none, and neither is what stands before the first.
        assert!(without_text(printed.as_bytes(), &[]).is_empty());
        let found = without_text(b"Binary files a and b differ\n\xff\n", &ids);
        assert!(found.is_empty());
    }
}
