//! `stats`: how many commits are linked, by agent, by author and by the paths that they touch (REQ-QUERY-008, ARCHITECTURE
//! section 5.7).

use std::collections::BTreeMap;

use register_core::ids::CommitId;
use register_core::json::Json;
use register_core::stats::{Commit, Count, MOST_BYTES, Stats};
use register_render::terminal::Safe;

use crate::advice;
use crate::code::{Code, Facts, Given, MOST_FAILURES, NO_COMMIT, Question, top_paths};
use crate::machine::Machine;
use crate::output::{Answer, integer, object};
use crate::place::enter_store;
use crate::show::{Depth, Sessions, read, why_cut};
use crate::view::{UNKNOWN_CLASSES, text};
use crate::words::{digits, repeated, size, things};

/// How many commits are read at once.
const AT_ONCE: usize = 1_000;

/// What every answer ends with (ARCHITECTURE section 5.7).
const NOTE: &str =
    "A link says that a session was recorded with a commit, not who wrote its changes.";

/// Everything that `stats` says.
#[derive(Default)]
struct Found {
    stats: Stats,
    /// Whether the clone may lack a part of the range, and why.
    cut: Option<&'static str>,
    /// Whether the branch has no commit yet, so that the default range has none.
    has_no_commit: bool,
    /// How many commits may have more sessions than were counted.
    unsure: u64,
    /// The commits whose author or message could not be read.
    unread: u64,
    /// The commits whose paths are not known: at the end of a shallow history, where Git gave no answer, and where it was not
    /// asked any more.
    at_the_end: u64,
    without_paths: u64,
    not_asked: u64,
    has_unknown_classes: bool,
}

/// The answer of `gitregister stats`.
pub fn run(machine: &mut impl Machine, range: &str, program: &str) -> Answer {
    match count(machine, range, program) {
        Ok(found) => Answer {
            json: json(&found),
            ..Answer::done(lines(&found))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn count(machine: &mut impl Machine, range: &str, program: &str) -> Result<Found, String> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let what = "the paths of the commits cannot be counted here";
    if let Some(problem) = code.would_fetch(what) {
        return Err(format!("{problem}."));
    }
    let Some(mut walk) = code.walk_unless_unborn(range)? else {
        return Ok(Found {
            has_no_commit: true,
            ..Found::default()
        });
    };
    let ends = code.listed_ends()?;
    let is_shallow = ends.is_some();
    let ends = ends.unwrap_or_default();
    let mut found = Found::default();
    let mut question = Question::top_paths();
    while !walk.is_over {
        let ids = code.next(&mut walk, usize::MAX)?;
        for ids in ids.chunks(AT_ONCE) {
            let commits = code.read(&mut walk, ids)?;
            let answers = read(code.machine(), &layout, &commits, false, Depth::Keys);
            let answers = answers.map_err(|error| advice::of_store(&error, program))?;
            found.has_unknown_classes |= answers.has_unknown_classes;
            let here: Vec<CommitId> = commits.iter().map(|one| one.commit.id.clone()).collect();
            let facts = code.facts(&here, &ends)?;
            // A merge touches no path of its own, and at its end Git shows a shallow history as if it had added every file.
            let is_compared = |one: &&CommitId| {
                facts
                    .get(*one)
                    .is_some_and(|facts| match facts.parents.len() {
                        0 => !facts.is_end,
                        parents => parents == 1,
                    })
            };
            let compared = here.iter().filter(is_compared);
            let lines: Vec<String> = compared.map(|id| id.as_str().to_string()).collect();
            let mut left = &lines[..];
            let mut printed = Vec::new();
            while !left.is_empty() {
                let (count, answer) = code.some_of(&mut question, left)?;
                left = &left[count..];
                match answer {
                    Given::Printed(answer) => printed.push(answer),
                    Given::Nothing => found.without_paths += count as u64,
                    Given::NotAsked => found.not_asked += count as u64,
                }
            }
            let mut paths = BTreeMap::new();
            for printed in &printed {
                paths.extend(top_paths(printed)?);
            }
            for (told, sessions) in commits.iter().zip(&answers.commits) {
                let id = &told.commit.id;
                let facts = facts.get(id);
                found.see(sessions, facts);
                let linked = sessions.answer.sessions.iter();
                let commit = Commit {
                    sessions: linked.map(|one| &one.facts.key).collect(),
                    names_one: !sessions.named.is_empty(),
                    author: facts.map(|facts| facts.author.as_ref()),
                    paths: paths.remove(id).unwrap_or_default(),
                };
                let added = found.stats.add(&commit);
                added.map_err(|_| too_many_names(range))?;
            }
            // One was not here, and the walk goes on in another way.
            if commits.len() < ids.len() {
                break;
            }
        }
    }
    found.cut = why_cut(is_shallow, walk.is_cut);
    Ok(found)
}

fn too_many_names(range: &str) -> String {
    format!(
        "the authors and the directories of '{}' have too many different names: more than {}. Name a shorter range.",
        repeated(range),
        size(MOST_BYTES as u64)
    )
}

impl Found {
    /// Notes what is not known of a commit.
    fn see(&mut self, sessions: &Sessions, facts: Option<&Facts>) {
        self.unsure += u64::from(sessions.answer.newer_format);
        self.unread += u64::from(sessions.is_unread || facts.is_none());
        self.at_the_end += u64::from(facts.is_some_and(|facts| facts.is_end));
    }

    /// What may be missing from the numbers of these commits, in sentences.
    fn missing(&self) -> Vec<String> {
        let mut notes = Vec::new();
        let commits = |count: u64| (count > 0).then(|| (things(count, "commit"), count == 1));
        if let Some((commits, is_one)) = commits(self.at_the_end) {
            let (was, their) = if is_one {
                ("was", "its")
            } else {
                ("were", "their")
            };
            notes.push(format!(
                "This shallow clone does not have what {commits} {was} made from, so {their} paths are not counted."
            ));
        }
        if let Some((commits, is_one)) = commits(self.without_paths) {
            let their = if is_one { "its" } else { "their" };
            notes.push(format!(
                "{commits} could not be compared with the one before, so {their} paths are not counted. 'git show' of one of them says why."
            ));
        }
        if let Some((commits, is_one)) = commits(self.not_asked) {
            let their = if is_one { "its" } else { "their" };
            notes.push(format!(
                "Git failed {MOST_FAILURES} times in a row and was not asked any more about {commits}, so {their} paths are not counted either."
            ));
        }
        if let Some((commits, _)) = commits(self.unread) {
            notes.push(format!(
                "The author or the message of {commits} could not be read, so what it says is not counted."
            ));
        }
        if let Some((commits, is_one)) = commits(self.unsure) {
            let have = if is_one { "has" } else { "have" };
            notes.push(format!(
                "{commits} {have} records of a newer format and may have more sessions: update gitregister to read them."
            ));
        }
        notes.extend(
            self.has_unknown_classes
                .then(|| UNKNOWN_CLASSES.to_string()),
        );
        notes
    }
}

fn lines(found: &Found) -> Vec<Safe> {
    let stats = &found.stats;
    let all = stats.all();
    let mut first = format!(
        "{}: {} linked to a session",
        things(all.commits, "commit"),
        digits(all.linked)
    );
    if stats.named_only() > 0 {
        first += &format!(
            ", {} whose message only names one",
            digits(stats.named_only())
        );
    }
    let mut lines = vec![first];
    let agents = stats.providers().into_iter();
    let agents = agents.map(|one| (one.commits, one.sessions, one.kind.to_string()));
    table(&mut lines, "sessions", "agent", agents.collect());
    let row = |count: Count, name: String| (count.commits, count.linked, name);
    let authors = stats.authors().into_iter();
    let authors = authors.map(|(address, count)| match address {
        "" => row(count, "(no address)".to_string()),
        address => row(count, address.to_string()),
    });
    table(&mut lines, "linked", "author", authors.collect());
    let paths = stats.paths();
    let first = paths.first.iter();
    let mut rows: Vec<Row> = first
        .map(|(path, count)| row(*count, String::from_utf8_lossy(path).into_owned()))
        .collect();
    let (others, count) = paths.others;
    if others > 0 {
        rows.push(row(count, things(others, "other path")));
    }
    table(&mut lines, "linked", "path", rows);
    lines.push(String::new());
    let cut = found.cut.map(str::to_string).into_iter();
    let mut notes: Vec<String> = cut.chain(found.missing()).collect();
    if found.has_no_commit {
        notes.push(format!("{NO_COMMIT}, so there is nothing to count."));
    }
    if !notes.is_empty() {
        lines.extend(notes);
        lines.push(String::new());
    }
    lines.push(NOTE.to_string());
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// Commits, a second number, and what they are of.
type Row = (u64, u64, String);

/// Adds a table under its heading, unless it is empty. The names stand last, because they can have any length.
fn table(lines: &mut Vec<String>, second: &str, name: &str, rows: Vec<Row>) {
    if rows.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("commits  {second}  {name}"));
    let width = second.len();
    let rows = rows.into_iter().map(|(commits, other, name)| {
        format!("{:>7}  {:>width$}  {name}", digits(commits), digits(other))
    });
    lines.extend(rows);
}

fn json(found: &Found) -> Vec<(String, Json)> {
    let stats = &found.stats;
    let all = stats.all();
    let counted = |name: &str, value: Json, count: Count| {
        object([
            (name, value),
            ("commits", integer(count.commits)),
            ("linked", integer(count.linked)),
        ])
    };
    let providers = stats.providers().into_iter().map(|one| {
        object([
            ("kind", text(one.kind)),
            ("commits", integer(one.commits)),
            ("sessions", integer(one.sessions)),
        ])
    });
    let authors = stats.authors().into_iter();
    let authors = authors.map(|(address, count)| counted("address", text(address), count));
    let paths = stats.paths();
    let (others, touched) = paths.others;
    let first = paths.first.iter();
    let first =
        first.map(|(path, count)| counted("path", text(&String::from_utf8_lossy(path)), *count));
    let range = object([
        ("commits", integer(all.commits)),
        ("isCut", Json::Bool(found.cut.is_some())),
    ]);
    let commits = object([
        ("all", integer(all.commits)),
        ("linked", integer(all.linked)),
        ("namedOnly", integer(stats.named_only())),
    ]);
    let members = [
        ("range", range),
        ("commits", commits),
        ("providers", Json::Array(providers.collect())),
        ("authors", Json::Array(authors.collect())),
        ("paths", Json::Array(first.collect())),
        ("otherPaths", counted("paths", integer(others), touched)),
        ("note", text(NOTE)),
        ("mayBeIncomplete", Json::Bool(!found.missing().is_empty())),
    ];
    members
        .map(|(name, value)| (name.to_string(), value))
        .into()
}
