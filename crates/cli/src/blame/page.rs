//! What `blame` prints of what was found.

use std::collections::BTreeSet;

use register_core::blame::{Blame, Hunk};
use register_core::ids::CommitId;
use register_core::json::Json;
use register_render::terminal::{Colour, Safe, Sessions as Of, sessions_column};

use super::Found;
use crate::named::short;
use crate::output::integer;
use crate::show::Sessions;
use crate::view::{UNKNOWN_CLASSES, present, text};

/// What stands in the place of a commit's digits.
const NOT_COMMITTED: &str = "not committed";

/// The most bytes of the paths in one document (FORMATS section 8). A name can have any length, and the document has it again
/// for each hunk.
const MAX_ORIGINAL_PATHS: usize = 16 * 1024 * 1024;

/// What a line says of the sessions of its commit.
pub struct Column {
    shown: Safe,
    has_named: bool,
    may_be_incomplete: bool,
}

/// The column of `log`.
pub fn column(sessions: &Sessions) -> Column {
    let linked = sessions.answer.sessions.iter();
    let kinds: BTreeSet<&str> = linked.map(|one| one.facts.key.provider()).collect();
    let may_be_incomplete = sessions.may_be_incomplete();
    Column {
        shown: sessions_column(&Of {
            linked: sessions.answer.sessions.len(),
            kinds: &Vec::from_iter(kinds),
            named: sessions.named.len(),
            may_be_incomplete,
        }),
        has_named: !sessions.named.is_empty(),
        may_be_incomplete,
    }
}

/// A line for each line of the file, as `git blame` has them: the commit, its sessions in the place of the author and the
/// date, the number and the text.
pub fn lines(blame: &Blame<'_>, found: &Found, has_colour: bool, program: &str) -> Vec<Safe> {
    let ends = blame
        .hunks
        .iter()
        .map(|hunk| hunk.start.saturating_add(hunk.lines - 1));
    let width = ends.max().unwrap_or_default().to_string().len();
    let nobody = sessions_column(&Of {
        linked: 0,
        kinds: &[],
        named: 0,
        may_be_incomplete: false,
    });
    let mut texts = blame.lines.iter();
    let mut lines = Vec::with_capacity(blame.lines.len());
    for hunk in &blame.hunks {
        let commit = hunk.commit.as_ref();
        let column = commit.and_then(|id| found.columns.get(id));
        let id = commit.map_or(NOT_COMMITTED, |id| short(id.as_str()));
        let mut start = Safe::escape(id);
        if has_colour && commit.is_some() {
            start = start.painted(Colour::Yellow);
        }
        // Outside the colour, which is no part of the width.
        let gap = NOT_COMMITTED.len().saturating_sub(id.len()) + 1;
        start.push(&Safe::escape(&format!("{:gap$}(", "")));
        start.push(column.map_or(&nobody, |column| &column.shown));
        for number in (hunk.start..).take(hunk.lines as usize) {
            let Some(text) = texts.next() else { break };
            let mut line = start.clone();
            line.push(&Safe::escape(&format!(" {number:width$}) ")));
            line.push(&Safe::line(&String::from_utf8_lossy(text)));
            lines.push(line);
        }
    }
    let last = last_lines(found, program);
    if !lines.is_empty() && !last.is_empty() {
        lines.push(Safe::default());
    }
    lines.extend(last.iter().map(|line| Safe::escape(line)));
    lines
}

/// What explains the signs of the lines, and what may be missing.
fn last_lines(found: &Found, program: &str) -> Vec<String> {
    let mut last = Vec::new();
    if found.columns.values().any(|column| column.has_named) {
        last.push(format!(
            "~ and a number: so many sessions are named in the message, not recorded. '{program} show <commit>' lists them."
        ));
    }
    if found
        .columns
        .values()
        .any(|column| column.may_be_incomplete)
    {
        last.push(format!(
            "?: the commit may have more sessions. '{program} show <commit>' says why."
        ));
    }
    if found.is_cut {
        last.push(
            "This clone is shallow: a line that is older than what it has is blamed on the oldest commit that it has."
                .to_string(),
        );
    }
    if found.has_unknown_classes {
        last.push(UNKNOWN_CLASSES.to_string());
    }
    last
}

/// The path of a hunk when the document has it, which is when it is not that of the file.
fn original_path<'b>(hunk: &'b Hunk, path: &str) -> Option<&'b str> {
    Some(&*hunk.original_path).filter(|original| *original != path)
}

/// Whether the paths in the document would be more than it can have.
pub fn has_too_long_paths(path: &str, blame: &Blame<'_>) -> bool {
    let paths = blame.hunks.iter();
    let lengths = paths.filter_map(|hunk| Some(original_path(hunk, path)?.len()));
    lengths.fold(0, usize::saturating_add) > MAX_ORIGINAL_PATHS
}

/// The document of FORMATS section 8. It has no text of the file.
pub fn json(
    path: &str,
    rev: Option<&CommitId>,
    blame: &Blame<'_>,
    found: Found,
) -> Vec<(String, Json)> {
    let may_be_incomplete = found.may_be_incomplete || found.has_unknown_classes;
    present([
        ("path", Some(text(path))),
        ("rev", rev.map(|rev| text(rev.as_str()))),
        (
            "hunks",
            Some(Json::Array(
                blame.hunks.iter().map(|one| hunk(one, path)).collect(),
            )),
        ),
        ("commits", Some(Json::Array(found.documents))),
        ("historyIsCut", Some(Json::Bool(found.is_cut))),
        ("mayBeIncomplete", Some(Json::Bool(may_be_incomplete))),
    ])
}

fn hunk(hunk: &Hunk, path: &str) -> Json {
    Json::Object(present([
        ("start", Some(integer(hunk.start))),
        ("lines", Some(integer(hunk.lines))),
        ("commit", hunk.commit.as_ref().map(|id| text(id.as_str()))),
        ("originalStart", Some(integer(hunk.original_start))),
        ("originalPath", original_path(hunk, path).map(text)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-003, ARCHITECTURE section 7.5: the colour is around the digits alone, and moves nothing.
    #[test]
    fn only_the_digits_of_a_commit_have_a_colour() {
        let id = CommitId::new(&"ab".repeat(20)).unwrap();
        let hunk = |start, commit| Hunk {
            start,
            lines: 1,
            commit,
            original_start: 1,
            original_path: "f".into(),
        };
        let blame = Blame {
            hunks: vec![hunk(9, Some(id)), hunk(10, None)],
            lines: vec![b"one", b"\ttwo"],
        };
        let shown = |has_colour| {
            let lines = lines(&blame, &Found::default(), has_colour, "gitregister");
            let lines = lines.iter().map(|line| line.as_str().to_string());
            lines.collect::<Vec<String>>()
        };
        let rest = |number: &str| format!("({:22} {number}) ", "-");
        let expected = [
            format!("{}  {}one", "ab".repeat(6), rest(" 9")),
            format!("not committed {}\ttwo", rest("10")),
        ];
        assert_eq!(shown(false), expected);
        let digits = "ab".repeat(6);
        let painted = format!("\u{1b}[33m{digits}\u{1b}[0m");
        let expected = expected.map(|line| line.replace(&digits, &painted));
        assert_eq!(shown(true), expected);
    }
}
