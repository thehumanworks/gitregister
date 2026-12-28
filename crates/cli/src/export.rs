//! `export`: the lines that commits add and the sessions that wrote them, for other programs (REQ-QUERY-007, ARCHITECTURE
//! section 5.7, FORMATS section 9).

mod looked;
mod notes;
mod private;
mod tree;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use register_adapters::Moment;
use register_core::agent_trace::{Record, Search, Session, Tie, Writers, first_link};
use register_core::ids::{CommitId, SessionKey};
use register_core::ledger::LogicalLink;
use register_core::patch::{self, Added};
use register_core::record::SessionBody;
use register_host::{Layout, StoreError};
use register_render::terminal::JsonText;

use crate::advice;
use crate::code::{Code, Facts, Given, Question, Walk, not_understood};
use crate::log::Out;
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::enter_store;
use crate::show::{Answers, Depth, Sessions, read, why_cut};
use crate::why::sessions::{Looked, Register};
use crate::words::repeated;
use notes::{Notes, Unread};

/// The one format there is.
const AGENT_TRACE: &str = "agent-trace";

/// How many commits are looked at at once, and of how many linked ones the lines are held at most.
const AT_ONCE: usize = 1_000;
const LINES_AT_ONCE: usize = 100;

/// Looks at the value of `--format`. The error says which values there are.
pub fn check_format(given: Option<&str>) -> Result<(), String> {
    match given {
        Some(AGENT_TRACE) => Ok(()),
        Some(other) => Err(format!(
            "'{}' is no format that is exported: --format takes '{AGENT_TRACE}'.",
            repeated(other)
        )),
        None => Err(format!(
            "'export' needs --format, which takes '{AGENT_TRACE}'."
        )),
    }
}

/// Why an export ended before its end.
enum Stop {
    /// Nobody reads any more, or the output cannot be written. Who prints the answer says so.
    Output,
    Problem(String),
}

impl From<String> for Stop {
    fn from(problem: String) -> Stop {
        Stop::Problem(problem)
    }
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Stop {
        Stop::Output
    }
}

/// A commit with a link that counts.
struct Commit<'a> {
    id: &'a CommitId,
    /// Those that are looked at, by their start, the last one last. Of several that wrote the same lines the last one counts.
    sessions: Vec<Session<'a>>,
    facts: Option<Facts>,
}

/// What is known everywhere in an export.
struct Export<'m, 'o, 'p, M> {
    code: Code<'m, M>,
    layout: &'m Layout,
    out: &'p mut Out<'o>,
    /// The commit that the walk begins with. What it has says which file a path of a call means, beside the commit itself.
    tip: Option<CommitId>,
    /// Where a shallow clone says that its history ends.
    ends: BTreeSet<CommitId>,
    question: Question,
    /// What the ledger said when it was last read, and whether it was too large then to be read whole.
    register: Option<Register>,
    is_too_large: bool,
    /// The sessions that the records name which were written so far.
    named: BTreeSet<SessionKey>,
    notes: Notes,
}

/// Writes the records of a range, and gives the answer that is left to print: what is to be said beside them.
pub fn run<M: Machine>(machine: &mut M, range: &str, out: &mut Out<'_>, program: &str) -> Answer {
    let written = write(machine, range, out, program);
    let (notes, end) = written.unwrap_or_else(|stop| (Notes::default(), Err(stop)));
    let problem = match end {
        Ok(()) | Err(Stop::Output) => None,
        Err(Stop::Problem(problem)) => Some(problem),
    };
    let status = match problem {
        None => Status::Done,
        Some(_) => Status::Failed,
    };
    Answer {
        // All that goes to standard output is there.
        page: Some(Box::new(|_| Ok(()))),
        notes: notes.in_words(program),
        problem,
        status,
        ..Answer::done(Vec::new())
    }
}

/// Writes the records, and gives what is to be said beside them with how it ended. The reader has what was written before a
/// problem, so the notes belong to that. An error alone means that there is no record.
fn write<M: Machine>(
    machine: &mut M,
    range: &str,
    out: &mut Out<'_>,
    program: &str,
) -> Result<(Notes, Result<(), Stop>), Stop> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    if let Some(problem) = code.would_fetch("the lines that commits add cannot be read here") {
        return Err(Stop::Problem(format!("{problem}.")));
    }
    let Some(mut walk) = code.walk_unless_unborn(range)? else {
        let notes = Notes {
            has_no_commit: true,
            ..Notes::default()
        };
        return Ok((notes, Ok(())));
    };
    let ends = code.listed_ends()?;
    let is_shallow = ends.is_some();
    let mut export = Export {
        code,
        layout: &layout,
        out,
        tip: None,
        ends: ends.unwrap_or_default(),
        question: Question::added_lines(),
        register: None,
        is_too_large: false,
        named: BTreeSet::new(),
        notes: Notes::default(),
    };
    let end = match export.all(&mut walk) {
        Err(stop) if export.named.is_empty() => return Err(stop),
        end => end.and(export.look_again()),
    };
    export.notes.cut = why_cut(is_shallow, walk.is_cut);
    Ok((export.notes, end))
}

impl<M: Machine> Export<'_, '_, '_, M> {
    fn of_store(&self, error: &StoreError) -> String {
        advice::of_store(error, self.code.program())
    }

    /// Writes the records of all commits of a range.
    fn all(&mut self, walk: &mut Walk) -> Result<(), Stop> {
        while !walk.is_over {
            let ids = self.code.next(walk, usize::MAX)?;
            for ids in ids.chunks(AT_ONCE) {
                let commits = self.code.read(walk, ids)?;
                if let (None, Some(first)) = (&self.tip, commits.first()) {
                    self.tip = Some(first.commit.id.clone());
                }
                let machine = self.code.machine();
                let answers = read(machine, self.layout, &commits, false, Depth::Keys);
                let answers = answers.map_err(|error| self.of_store(&error))?;
                self.records(&answers)?;
                // One was not here, and the walk goes on in another way.
                if commits.len() < ids.len() {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Writes the records of these commits.
    fn records(&mut self, answers: &Answers) -> Result<(), Stop> {
        self.notes.has_unknown_classes |= answers.has_unknown_classes;
        let unsure = answers.commits.iter().filter(|one| one.answer.newer_format);
        let unsure = unsure.map(|one| one.answer.commit.clone());
        self.notes.unsure.extend(unsure);
        let is_linked = |one: &&Sessions| !one.answer.sessions.is_empty();
        let linked: Vec<&Sessions> = answers.commits.iter().filter(is_linked).collect();
        for some in linked.chunks(LINES_AT_ONCE) {
            let ids: Vec<CommitId> = some.iter().map(|one| one.answer.commit.clone()).collect();
            let mut facts = self.code.facts(&ids, &self.ends)?;
            let (at, looked) = self.look(some).map_err(|error| self.of_store(&error))?;
            let commits: Vec<Commit<'_>> = some
                .iter()
                .zip(&at)
                .map(|(one, keys)| Commit {
                    id: &one.answer.commit,
                    sessions: sessions_of(one, keys, &looked),
                    facts: facts.remove(&one.answer.commit),
                })
                // Private sessions are left out, and one that only these worked on has no record.
                .filter(|one| first_link(&one.sessions).is_some())
                .collect();
            // Those that nobody can compare with what they were made from are written in their place among the others.
            let mut left = &commits[..];
            while let Some(first) = left.first() {
                if let Err(why) = line_for(first) {
                    self.unread(first, why)?;
                    left = &left[1..];
                    continue;
                }
                let lines = left.iter().map_while(|one| line_for(one).ok());
                let lines: Vec<String> = lines.collect();
                let (mut count, printed) = self.code.some_of(&mut self.question, &lines)?;
                let printed = match printed {
                    Given::Printed(printed) => printed,
                    Given::Nothing => {
                        self.unread(first, Unread::NotGiven)?;
                        left = &left[count..];
                        continue;
                    }
                    Given::NotAsked => {
                        for one in &left[..count] {
                            self.unread(one, Unread::NotAsked)?;
                        }
                        left = &left[count..];
                        continue;
                    }
                };
                match patch::read(&printed) {
                    Ok(changed) => {
                        let mut changed = changed.into_iter().peekable();
                        let files = left[..count].iter().map(|one| {
                            // Git prints nothing for a commit that changes nothing.
                            let own = changed.next_if(|changed| changed.commit == *one.id);
                            own.map(|own| own.files).unwrap_or_default()
                        });
                        let files: Vec<Vec<Added<'_>>> = files.collect();
                        if changed.next().is_some() {
                            return Err(not_understood("diff-tree").into());
                        }
                        self.write_some(&left[..count], &files, &looked)?;
                    }
                    // Fewer of them may be read.
                    Err(_) if count > 1 => {
                        self.question.ask_for_less(count);
                        count = 0;
                    }
                    Err(_) => self.unread(first, Unread::NotGiven)?,
                }
                left = &left[count..];
            }
        }
        Ok(())
    }

    /// Writes the record of a commit whose lines are not known.
    fn unread(&mut self, commit: &Commit<'_>, why: Unread) -> Result<(), Stop> {
        self.notes
            .unread
            .entry(why)
            .or_default()
            .push(commit.id.clone());
        self.write_one(commit, None)
    }

    /// Finds who wrote the lines of these commits and writes their records. Each transcript is read once for all of them.
    fn write_some(
        &mut self,
        commits: &[Commit<'_>],
        files: &[Vec<Added<'_>>],
        looked: &[Looked],
    ) -> Result<(), Stop> {
        let committed = |commit: &Commit<'_>| commit.facts.as_ref().map_or(0, |it| it.committed);
        let searches = commits.iter().zip(files);
        let mut searches: Vec<Search<'_>> = searches
            .map(|(commit, files)| Search::new(files, committed(commit)))
            .collect();
        let with_lines = commits
            .iter()
            .zip(files)
            .filter(|(_, files)| !files.is_empty());
        let keys = with_lines.flat_map(|(commit, _)| commit.sessions.iter().map(|one| one.key));
        let keys: BTreeSet<&SessionKey> = keys.collect();
        for session in looked.iter().filter(|one| keys.contains(&one.facts.key)) {
            let key = &session.facts.key;
            let places = commits.iter();
            let places = places.map(|one| one.sessions.iter().position(|one| one.key == key));
            let places: Vec<Option<usize>> = places.collect();
            let is_read = self.calls(session, |call| {
                for (place, search) in places.iter().zip(&mut searches) {
                    if let Some(at) = place {
                        search.call(*at, call);
                    }
                }
            });
            if !is_read.map_err(|error| self.of_store(&error))? {
                let without = match session.is_linked {
                    true => &mut self.notes.without_transcript,
                    false => &mut self.notes.started_without,
                };
                without.insert(key.clone());
            }
        }
        for ((commit, files), search) in commits.iter().zip(files).zip(searches) {
            let mut questions = search.questions();
            let is_asked =
                tree::answer(&mut self.code, commit.id, self.tip.as_ref(), &mut questions)?;
            if search.is_cut_off() || !is_asked {
                self.notes.cut_off.push(commit.id.clone());
            }
            self.write_one(commit, Some((files, &search.writers(&questions))))?;
        }
        Ok(())
    }

    /// Writes a record, so that the reader has it now.
    fn write_one(
        &mut self,
        commit: &Commit<'_>,
        files: Option<(&[Added<'_>], &Writers)>,
    ) -> Result<(), Stop> {
        let at = first_link(&commit.sessions).and_then(|at| Moment::from_seconds(at.seconds()));
        let record = Record {
            commit: commit.id,
            // Every time that a link can hold is before the year 9999.
            timestamp: &at.map(Moment::to_rfc3339).unwrap_or_default(),
            program_version: crate::VERSION,
            sessions: &commit.sessions,
            files,
        };
        for session in record.named() {
            if !self.named.contains(session) {
                self.named.insert(session.clone());
            }
        }
        let mut line = String::new();
        record
            .write(&mut JsonText::new(&mut line))
            .map_err(|_| Stop::Output)?;
        line.push('\n');
        self.out.write_all(line.as_bytes())?;
        self.out.flush()?;
        Ok(())
    }
}

/// The commit and its first parent, as Git is asked about them. None for one at the end of a shallow history: Git would show it
/// as if it had added every file.
fn line_for(commit: &Commit<'_>) -> Result<String, Unread> {
    let facts = commit.facts.as_ref().ok_or(Unread::NotGiven)?;
    match facts.parents.first() {
        Some(parent) => Ok(format!("{} {}", commit.id.as_str(), parent.as_str())),
        None if facts.is_end => Err(Unread::End),
        None => Ok(commit.id.as_str().to_string()),
    }
}

/// These sessions of a commit, in the order in which they were looked at.
fn sessions_of<'a>(
    commit: &'a Sessions,
    keys: &BTreeSet<SessionKey>,
    looked: &'a [Looked],
) -> Vec<Session<'a>> {
    let links = commit.answer.sessions.iter();
    let links: BTreeMap<&SessionKey, &[LogicalLink]> =
        links.map(|one| (&one.facts.key, &one.links[..])).collect();
    let looked = looked.iter().filter(|one| keys.contains(&one.facts.key));
    let sessions = looked.filter_map(|one| {
        let key = &one.facts.key;
        let tie = match links.get(key) {
            Some(links) => Tie::Links(links),
            None => Tie::StartedBy(one.facts.parent.as_ref()?),
        };
        Some(Session {
            key,
            tie,
            provider: one.shown().body().map(SessionBody::provider),
        })
    });
    sessions.collect()
}
