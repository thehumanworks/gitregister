//! Reads the patches that `git diff-tree` prints, for the lines that commits add (ARCHITECTURE section 5.7, `export`;
//! REQ-QUERY-007).
//!
//! A patch holds the text of files, so its lines can look like anything, the headers of a patch included. What tells them apart
//! is how many lines each hunk says that it has. A patch that does not hold what it says is refused as a whole: a record that
//! lacks lines would say less than the commit does, and nobody would see it.

use std::fmt;

use register_kernel::sha256::Sha256;

use crate::ids::CommitId;

/// The most runs of a patch that are read. Each takes a hundred bytes and more until its record is written, and a patch can have
/// one for every twenty of its own.
pub const MOST_RUNS: usize = 1 << 20;

/// The ends of the headers `index` and `new file mode` of a submodule. Git shows the commit that it names as a line, which no
/// file has.
const SUBMODULE: &[u8] = b" 160000";

/// How the lines begin that can stand between the name of a file and its first hunk, beside `+++ `.
const HEADERS: [&[u8]; 13] = [
    b"index ",
    b"new file mode ",
    b"Binary files ",
    b"--- ",
    b"old mode ",
    b"new mode ",
    b"deleted file mode ",
    b"copy from ",
    b"copy to ",
    b"rename from ",
    b"rename to ",
    b"similarity index ",
    b"dissimilarity index ",
];

/// A commit with the files to which it adds lines, in the order of Git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed<'p> {
    pub commit: CommitId,
    pub files: Vec<Added<'p>>,
}

/// The lines that a commit adds to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added<'p> {
    /// The path from the top of the repository, which can be any bytes.
    pub path: Vec<u8>,
    /// In the order of the file. There is one at least.
    pub runs: Vec<Run<'p>>,
}

/// Added lines that stand together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run<'p> {
    start: u64,
    end: u64,
    /// The lines as the patch has them: each behind a `+` and with a line feed.
    text: &'p [u8],
    /// Whether the last line has no line feed in the file.
    is_open: bool,
}

/// What was read is no patch, or not all of one, or has more than [`MOST_RUNS`]. The number is that of the line, from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub line: u64,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {} of the patch cannot be read", self.line)
    }
}

impl<'p> Run<'p> {
    /// The number of the first line in the file, from one.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The number of the last line.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// How many bytes the patch has for it, which are as many as those of the lines or a few more.
    pub fn size(&self) -> usize {
        self.text.len()
    }

    /// The lines without their line feeds.
    pub fn lines(&self) -> impl Iterator<Item = &'p [u8]> + use<'p> {
        let text = self.text.strip_suffix(b"\n").unwrap_or(self.text);
        let lines = text.split(|byte| *byte == b'\n');
        lines.map(|line| line.strip_prefix(b"+").unwrap_or(line))
    }

    /// The SHA-256 of the lines as the file has them, with their line feeds, in hex.
    pub fn hash(&self) -> String {
        let mut hash = Sha256::new();
        let mut is_first = true;
        for line in self.lines() {
            if !is_first {
                hash.update(b"\n");
            }
            is_first = false;
            hash.update(line);
        }
        if !self.is_open {
            hash.update(b"\n");
        }
        register_kernel::hex::encode(&hash.finish())
    }
}

/// Reads what `diff-tree --stdin -p --unified=0` prints: before the patch of each commit a line with its ID. A commit that adds
/// no line to a file has no files here, and one of which Git printed nothing is not there.
pub fn read(printed: &[u8]) -> Result<Vec<Changed<'_>>, Unreadable> {
    let mut lines = Lines {
        rest: printed,
        number: 0,
    };
    let mut changed: Vec<Changed<'_>> = Vec::new();
    let mut file = File::default();
    let mut runs: usize = 0;
    while !lines.rest.is_empty() {
        let line = lines.next()?;
        if let Some(commit) = commit_id(line) {
            let files = Vec::new();
            changed.push(Changed { commit, files });
            file = File::default();
            continue;
        }
        let commit = changed.last_mut().ok_or(lines.wrong())?;
        if line.starts_with(b"diff --git ") {
            file = File {
                is_open: true,
                ..File::default()
            };
        } else if let Some(numbers) = line.strip_prefix(b"@@ ") {
            let hunk = Hunk::read(numbers).ok_or(lines.wrong())?;
            let Some(run) = file.hunk(&hunk, &mut lines)? else {
                continue;
            };
            if file.is_submodule {
                continue;
            }
            runs = runs.saturating_add(1);
            if runs > MOST_RUNS {
                return Err(lines.wrong());
            }
            match commit.files.last_mut().filter(|_| file.is_listed) {
                Some(added) => added.runs.push(run),
                None => {
                    let path = file.path.take().ok_or(lines.wrong())?;
                    let runs = vec![run];
                    commit.files.push(Added { path, runs });
                    file.is_listed = true;
                }
            }
        } else if !file.is_open || file.is_at_hunks || !file.header(line) {
            return Err(lines.wrong());
        }
    }
    Ok(changed)
}

/// What the headers of a file say, and how far its hunks were read.
#[derive(Default)]
struct File {
    /// Whether a file has begun.
    is_open: bool,
    /// The path that it has after the change, until it is listed.
    path: Option<Vec<u8>>,
    /// Whether the line with that path was there. A file that is gone has none.
    is_named: bool,
    is_submodule: bool,
    is_at_hunks: bool,
    is_listed: bool,
    /// The last line that a run has.
    last: u64,
}

impl File {
    /// Takes a line before the hunks, unless it is none that stands there.
    fn header(&mut self, line: &[u8]) -> bool {
        if let Some(name) = line.strip_prefix(b"+++ ") {
            self.is_named = true;
            if name == b"/dev/null" {
                return true;
            }
            self.path = path(name);
            return self.path.is_some();
        }
        let has_mode = line.starts_with(b"index ") || line.starts_with(b"new file mode ");
        self.is_submodule |= has_mode && line.ends_with(SUBMODULE);
        HEADERS.iter().any(|start| line.starts_with(start))
    }

    /// Reads the lines of a hunk, and gives those that it adds.
    fn hunk<'p>(
        &mut self,
        hunk: &Hunk,
        lines: &mut Lines<'p>,
    ) -> Result<Option<Run<'p>>, Unreadable> {
        let is_gone = self.path.is_none() && !self.is_listed;
        if !self.is_named || (is_gone && hunk.added > 0) {
            return Err(lines.wrong());
        }
        self.is_at_hunks = true;
        // The last line that it adds. Lines are counted from one, and a run stands behind the one before it.
        let last = hunk.start.checked_add(hunk.added.saturating_sub(1));
        let last = last.filter(|_| hunk.added == 0 || hunk.start > self.last);
        let end = last.ok_or(lines.wrong())?;
        lines.all_with(b'-', hunk.removed)?;
        lines.has_open_end();
        if hunk.added == 0 {
            return Ok(None);
        }
        let text = lines.all_with(b'+', hunk.added)?;
        self.last = end;
        Ok(Some(Run {
            start: hunk.start,
            end,
            text,
            is_open: lines.has_open_end(),
        }))
    }
}

/// The numbers of a hunk: how many lines it takes away, how many it adds, and which one in the new file is the first of these.
struct Hunk {
    removed: u64,
    start: u64,
    added: u64,
}

impl Hunk {
    /// Reads `-1,2 +3,4 @@`, which can have more text behind it.
    fn read(numbers: &[u8]) -> Option<Hunk> {
        let mut words = numbers.splitn(4, |byte| *byte == b' ');
        let (_, removed) = pair(words.next()?.strip_prefix(b"-")?)?;
        let (start, added) = pair(words.next()?.strip_prefix(b"+")?)?;
        words.next().filter(|end| *end == b"@@")?;
        Some(Hunk {
            removed,
            start,
            added,
        })
    }
}

/// A line and a number of lines, which is one when it is left out.
fn pair(text: &[u8]) -> Option<(u64, u64)> {
    let mut numbers = text.splitn(2, |byte| *byte == b',').map(number);
    let first = numbers.next()??;
    Some((first, numbers.next().unwrap_or(Some(1))?))
}

fn number(text: &[u8]) -> Option<u64> {
    let digits = text.iter().all(u8::is_ascii_digit);
    let text = std::str::from_utf8(text).ok().filter(|_| digits)?;
    text.parse().ok()
}

fn commit_id(line: &[u8]) -> Option<CommitId> {
    CommitId::new(std::str::from_utf8(line).ok()?)
}

/// The path of a file as the line `+++ ` has it. Behind a path with a blank Git puts a tab, so that other programs find its end.
fn path(name: &[u8]) -> Option<Vec<u8>> {
    let name = name.strip_suffix(b"\t").unwrap_or(name);
    let name = match name.strip_prefix(b"\"") {
        Some(quoted) => unquote(quoted.strip_suffix(b"\"")?)?,
        None => name.to_vec(),
    };
    let path = name.strip_prefix(b"b/")?;
    (!path.is_empty()).then(|| path.to_vec())
}

/// The bytes that Git wrote in the way of a string of C, without its quotes.
fn unquote(quoted: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = quoted.iter().copied();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'"' => return None,
            b'\\' => match bytes.next()? {
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 11,
                b'f' => 12,
                b'r' => b'\r',
                sign @ (b'"' | b'\\') => sign,
                digit => {
                    let digits = [digit, bytes.next()?, bytes.next()?];
                    let are_octal = digits.iter().all(|digit| (b'0'..=b'7').contains(digit));
                    let digits = std::str::from_utf8(&digits).ok().filter(|_| are_octal)?;
                    u8::from_str_radix(digits, 8).ok()?
                }
            },
            byte => byte,
        });
    }
    Some(out)
}

/// What is left to read.
struct Lines<'p> {
    rest: &'p [u8],
    /// How many lines were read.
    number: u64,
}

impl<'p> Lines<'p> {
    /// That the line that was read last does not belong there.
    fn wrong(&self) -> Unreadable {
        Unreadable { line: self.number }
    }

    /// The next line without its line feed. Git ends every line with one, so a line without one was cut off.
    fn next(&mut self) -> Result<&'p [u8], Unreadable> {
        self.number = self.number.saturating_add(1);
        let end = self.rest.iter().position(|byte| *byte == b'\n');
        let line = end.and_then(|end| self.rest.split_at_checked(end));
        let (line, rest) = line.ok_or(self.wrong())?;
        self.rest = rest.strip_prefix(b"\n").unwrap_or(rest);
        Ok(line)
    }

    /// The next lines, each of which has to begin with this sign.
    fn all_with(&mut self, sign: u8, count: u64) -> Result<&'p [u8], Unreadable> {
        let text = self.rest;
        for _ in 0..count {
            if self.next()?.first() != Some(&sign) {
                return Err(self.wrong());
            }
        }
        let read = text.len().saturating_sub(self.rest.len());
        Ok(text.get(..read).unwrap_or_default())
    }

    /// Reads the line that says that the one before it has no line feed in the file, if it is there.
    fn has_open_end(&mut self) -> bool {
        self.rest.starts_with(b"\\ ") && self.next().is_ok()
    }
}
