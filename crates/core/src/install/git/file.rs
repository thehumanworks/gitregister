//! The edits of a hook file. What `init` adds stands between two marker lines, right after the first line.
//!
//! The marker lines, [`OWN`] and [`FIRST_LINE`] are for ever: a later version finds by them what this one wrote.

use std::fmt;

use super::{Hook, Program};
use crate::install::Change;

const BEGIN: &str = "# >>> gitregister >>>";
const END: &str = "# <<< gitregister <<<";

/// Stands after the first marker in a file that `init` wrote. It is how such a file differs from a file of the user that
/// has nothing but a first line.
const OWN: &str = "# \"gitregister init\" wrote this file. \"gitregister uninstall\" deletes it, or only these lines if it has others.";

/// Stands after the first marker in a file that was there before.
const ADDED: &str =
    "# \"gitregister init\" added these lines. \"gitregister uninstall\" removes them.";

/// The first line of a file that `init` writes.
const FIRST_LINE: &str = "#!/bin/sh\n";

/// The shells whose scripts `init` adds lines to.
const SHELLS: [&str; 5] = ["sh", "bash", "dash", "zsh", "ksh"];

/// Why a hook file cannot be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The first line is not `#!` with one of the shells.
    NotAShellScript,
    /// The first line is the whole file and has no line feed.
    NoLineEnd,
    /// One marker line without the other, one of them twice, or the last before the first.
    MarkersDamaged,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::NotAShellScript => f.write_str(
                "it is not a script of sh, bash, dash, zsh or ksh; add the call to it by hand",
            ),
            Reason::NoLineEnd => f.write_str("its first line has no line end; add one"),
            Reason::MarkersDamaged => write!(
                f,
                "it does not have the lines `{BEGIN}` and `{END}` once each, in this order; \
                 delete them and the lines of gitregister between them"
            ),
        }
    }
}

impl std::error::Error for Reason {}

/// What becomes of a hook file that the lines are removed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// The file has no lines of `init`.
    Unchanged,
    /// The file gets these bytes.
    Write(Vec<u8>),
    /// The file has nothing but what `init` wrote.
    Delete,
}

/// What is at the place of a hook file, as far as it matters to the choice of a way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Nothing,
    /// A file that only `init` wrote.
    OnlyOurs,
    /// Anything else: also a symbolic link, a directory, or a file that cannot be read.
    Other,
}

/// What a regular file with these bytes, or no file, is to the choice of a way.
pub fn holds(file: Option<&[u8]>) -> Holds {
    match file.map(remove) {
        None => Holds::Nothing,
        Some(Ok(Removal::Delete)) => Holds::OnlyOurs,
        Some(_) => Holds::Other,
    }
}

/// The file of `hook` with the lines that call `program`: a new one if there is none, or the bytes of `file` with the
/// lines after the first line or, if it has the markers, between them.
pub fn add(file: Option<&[u8]>, hook: Hook, program: &Program) -> Result<Change, Reason> {
    let block = |note: &str| {
        let statements = hook.statements(program).join("\n");
        format!("{note}\n{statements}\n")
    };
    let Some(file) = file else {
        let text = format!("{FIRST_LINE}{BEGIN}\n{}{END}\n", block(OWN));
        return Ok(Change::Write(text.into_bytes()));
    };
    let mut lines = file.split_inclusive(|byte| *byte == b'\n');
    let first = lines.next().unwrap_or_default();
    if !is_shell(first) {
        return Err(Reason::NotAShellScript);
    }
    if !first.ends_with(b"\n") {
        return Err(Reason::NoLineEnd);
    }
    let (before, lines, after) = match Marked::find(file)? {
        Some(marked) => {
            let note = if marked.is_own() { OWN } else { ADDED };
            let before = [marked.before, marked.begin].concat();
            let after = [marked.end, marked.after].concat();
            (before, block(note), after)
        }
        None => {
            let lines = format!("{BEGIN}\n{}{END}\n", block(ADDED));
            let after = file.strip_prefix(first).unwrap_or_default();
            (first.to_vec(), lines, after.to_vec())
        }
    };
    let new = [before, lines.into_bytes(), after].concat();
    Ok(if new == file {
        Change::Unchanged
    } else {
        Change::Write(new)
    })
}

/// `file` without the markers and what is between them.
pub fn remove(file: &[u8]) -> Result<Removal, Reason> {
    let Some(marked) = Marked::find(file)? else {
        return Ok(Removal::Unchanged);
    };
    let rest = [marked.before, marked.after].concat();
    let is_nothing = rest.is_empty() || rest == FIRST_LINE.as_bytes();
    Ok(if marked.is_own() && is_nothing {
        Removal::Delete
    } else {
        Removal::Write(rest)
    })
}

/// The program that the lines of `init` in a hook file look for, if they are lines that `init` writes or wrote.
pub fn program(file: &[u8], hook: Hook) -> Option<Program> {
    let marked = Marked::find(file).ok()??;
    let between = std::str::from_utf8(marked.between).ok()?;
    let (note, statements) = between.split_once('\n')?;
    let program = Program::read(statements)?;
    // Before D110 pre-push discarded its input. Recognize the exact old block for upgrades.
    let previous = hook == Hook::PrePush
        && matches!(note, OWN | ADDED)
        && statements
            .strip_suffix('\n')
            .is_some_and(|body| body == program.run(&hook.arguments(), "</dev/null ").join("\n"));
    (previous || add(Some(file), hook, &program) == Ok(Change::Unchanged)).then_some(program)
}

/// A file in five parts: the marker lines, and what is before, between and after them.
#[derive(Default)]
struct Marked<'f> {
    before: &'f [u8],
    begin: &'f [u8],
    between: &'f [u8],
    end: &'f [u8],
    after: &'f [u8],
}

impl<'f> Marked<'f> {
    /// The parts of `file`, or `None` if it has neither marker.
    fn find(file: &'f [u8]) -> Result<Option<Marked<'f>>, Reason> {
        let mut begins = places(file, BEGIN);
        let mut ends = places(file, END);
        let (begin, end) = match (begins.next(), ends.next()) {
            (None, None) => return Ok(None),
            (Some(begin), Some(end)) => (begin, end),
            _ => return Err(Reason::MarkersDamaged),
        };
        if begins.next().is_some() || ends.next().is_some() {
            return Err(Reason::MarkersDamaged);
        }
        let part = |start: usize, end: usize| file.get(start..end).ok_or(Reason::MarkersDamaged);
        Ok(Some(Marked {
            before: part(0, begin.0)?,
            begin: part(begin.0, begin.1)?,
            // The last marker before the first one makes a range that ends before it starts.
            between: part(begin.1, end.0)?,
            end: part(end.0, end.1)?,
            after: part(end.1, file.len())?,
        }))
    }

    /// Whether `init` wrote the whole file.
    fn is_own(&self) -> bool {
        places(self.between, OWN).next().is_some()
    }
}

/// The start and the end of each line of `file` that is `marker`. Blanks around it do not count: an editor adds and
/// removes them.
fn places(file: &[u8], marker: &str) -> impl Iterator<Item = (usize, usize)> {
    let mut at: usize = 0;
    let lines = file
        .split_inclusive(|byte| *byte == b'\n')
        .map(move |line| {
            let start = at;
            at = at.saturating_add(line.len());
            (line, (start, at))
        });
    lines.filter_map(move |(line, place)| (line.trim_ascii() == marker.as_bytes()).then_some(place))
}

/// Whether the first line of a script names one of the shells, directly or through `env`, with or without its `-S`.
///
/// A carriage return is part of the last word, as it is to the system that runs the script.
pub(super) fn is_shell(line: &[u8]) -> bool {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    if line.contains(&b'\r') {
        return false;
    }
    let Some(line) = line.strip_prefix(b"#!") else {
        return false;
    };
    let mut words = line
        .split(|byte| matches!(byte, b' ' | b'\t'))
        .filter(|word| !word.is_empty());
    let mut name = words.next().and_then(file_name);
    if name == Some(b"env") {
        let mut words = words.skip_while(|word| *word == b"-S");
        name = words.next().and_then(file_name);
    }
    SHELLS.iter().any(|shell| name == Some(shell.as_bytes()))
}

/// What follows the last slash of a path.
fn file_name(path: &[u8]) -> Option<&[u8]> {
    path.rsplit(|byte| *byte == b'/').next()
}
