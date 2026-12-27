//! What `log` writes, piece by piece.

use std::collections::BTreeSet;
use std::io::{self, Write};

use register_core::json::Json;
use register_render::terminal::{Colour, Safe, Sessions as Column, sessions_column};

use super::{Asked, End, Out};
use crate::code::Commit;
use crate::named::short;
use crate::show::{Answers, Sessions, commit_document};
use crate::view::{UNKNOWN_CLASSES, commit_line, present, text};

pub struct Page<'p, 'o> {
    asked: &'p Asked<'p>,
    out: &'p mut Out<'o>,
    program: &'p str,
    /// What was added and not written yet.
    waiting: String,
    has_begun: bool,
    /// Whether a line has the mark for sessions that are only named, and the one for a commit that may have more.
    has_named: bool,
    has_unsure: bool,
}

impl<'p, 'o> Page<'p, 'o> {
    pub fn new(asked: &'p Asked<'p>, out: &'p mut Out<'o>, program: &'p str) -> Page<'p, 'o> {
        Page {
            asked,
            out,
            program,
            waiting: String::new(),
            has_begun: false,
            has_named: false,
            has_unsure: false,
        }
    }

    /// Whether a commit was added, so that what follows has to go on from there.
    pub fn has_begun(&self) -> bool {
        self.has_begun
    }

    /// Adds a commit. It is written with the next [`Page::write`].
    pub fn add(&mut self, commit: &Commit, sessions: &Sessions, answers: &Answers) {
        if self.asked.as_json {
            let before = if self.has_begun {
                ","
            } else {
                "{\"commits\":["
            };
            let document = Safe::json(&commit_document(commit, sessions, answers));
            self.waiting.push_str(before);
            self.waiting.push_str(document.as_str());
        } else {
            let line = self.line(commit, sessions);
            self.push(&line);
        }
        self.has_begun = true;
    }

    /// Writes what was added, so that the reader has it now.
    pub fn write(&mut self) -> io::Result<()> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        let written = self.out.write_all(self.waiting.as_bytes());
        self.waiting.clear();
        written?;
        self.out.flush()
    }

    /// Ends the page with what is known when every commit was seen.
    pub fn end(&mut self, end: &End) -> io::Result<()> {
        if self.asked.as_json {
            let may_miss = end.may_be_incomplete
                || end.is_unsure
                || !end.unread.is_empty()
                || end.has_unknown_classes;
            self.close(&present([
                ("rangeIsCut", Some(Json::Bool(end.cut.is_some()))),
                ("mayBeIncomplete", Some(Json::Bool(may_miss))),
                ("hasMore", Some(Json::Bool(end.has_more))),
                ("queueNotRead", Some(Json::Bool(!self.asked.is_queue_read))),
            ]));
            return self.write();
        }
        let mut last = Vec::new();
        if self.has_named {
            last.push(format!(
                "~ and a number: so many sessions are named in the message, not recorded. '{} show <commit>' lists them.",
                self.program
            ));
        }
        if self.has_unsure {
            last.push(format!(
                "?: the commit may have more sessions. '{} show <commit>' says why.",
                self.program
            ));
        }
        last.extend(end.cut.map(str::to_string));
        if end.is_unsure {
            last.push(
                "A commit with a record of a newer format was left out. Only a newer gitregister can tell whether it belongs in the list."
                    .to_string(),
            );
        }
        last.extend(end.unread.iter().map(|id| {
            format!(
                "The commit {} was left out, but it may belong in the list: its message is too large to be read.",
                short(id.as_str())
            )
        }));
        if end.has_unknown_classes {
            last.push(UNKNOWN_CLASSES.to_string());
        }
        if self.has_begun && !last.is_empty() {
            self.push(&Safe::default());
        }
        for line in last {
            self.push(&Safe::escape(&line));
        }
        self.write()
    }

    /// Ends a page that cannot go on. The text form ends where it is: the message says why.
    pub fn break_off(&mut self, problem: &str) -> io::Result<()> {
        if self.asked.as_json {
            self.close(&present([("error", Some(text(problem)))]));
        }
        self.write()
    }

    /// The end of the array of the commits, and the members after it.
    fn close(&mut self, members: &[(String, Json)]) {
        if !self.has_begun {
            self.waiting.push_str("{\"commits\":[");
        }
        self.waiting.push(']');
        for (name, value) in members {
            let (name, value) = (Safe::json(&text(name)), Safe::json(value));
            self.waiting.push_str(&format!(",{name}:{value}"));
        }
        self.waiting.push_str("}\n");
    }

    fn push(&mut self, line: &Safe) {
        self.waiting.push_str(line.as_str());
        self.waiting.push('\n');
    }

    /// The commit's digits, the column of its sessions, and its subject.
    fn line(&mut self, commit: &Commit, sessions: &Sessions) -> Safe {
        let linked = sessions.answer.sessions.iter();
        let kinds: BTreeSet<&str> = linked.map(|one| one.facts.key.provider()).collect();
        let may_be_incomplete = sessions.may_be_incomplete();
        let column = sessions_column(&Column {
            linked: sessions.answer.sessions.len(),
            kinds: &Vec::from_iter(kinds),
            named: sessions.named.len(),
            may_be_incomplete,
        });
        self.has_named |= !sessions.named.is_empty();
        self.has_unsure |= may_be_incomplete;
        let words = commit_line(commit);
        let (id, subject) = words.split_once("  ").unwrap_or((&words, ""));
        let mut line = Safe::escape(id);
        if self.asked.has_colour {
            line = line.painted(Colour::Yellow);
        }
        let space = Safe::escape("  ");
        for part in [&space, &column, &space, &Safe::escape(subject)] {
            line.push(part);
        }
        line
    }
}
