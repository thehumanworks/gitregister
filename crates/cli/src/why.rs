//! `why`: which session wrote a line, with the tool call and the prompt in force (REQ-QUERY-004, ARCHITECTURE section 5.7).
//!
//! The answer is never more certain than what was found: `exact` only for a call that wrote the file and has the line in its
//! arguments, and that is known to have written this file, before the commit.

mod page;
mod search;
mod tree;

use std::collections::BTreeSet;
use std::rc::Rc;

use register_core::ids::{CommitId, SessionKey};
use register_core::json::Json;
use register_core::ledger::{Ledger, SessionState};
use register_core::query::{SessionFacts, session_facts};
use register_core::written::{Block, NEIGHBOURS, Wanted, line_block, with_started};
use register_host::{Host, Layout, StoreError};

use crate::advice;
use crate::blame::{self, Question, Words};
use crate::code::{Code, Commit};
use crate::content::{Content, contents, has_moved};
use crate::machine::Machine;
use crate::named::whole_ledger;
use crate::output::Answer;
use crate::place::{enter_store, open};
use crate::show::{Depth, Entries, Sessions, commit_document, read};
use crate::view::{Shown, State};
use crate::words::{digits, repeated, things};
use search::{Candidate, Written};

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

const WORDS: Words = Words {
    with_commit: "why HEAD <file>:<line>",
    by_hand: "'git blame' of the file",
    too_large: "Its lines are too long for this command.",
};

/// The arguments.
pub struct Asked<'a> {
    /// What names the commit whose file is meant. Without it that is the file of the working tree.
    pub rev: Option<&'a str>,
    pub file: &'a str,
    /// The number of the line in that file, from 1.
    pub line: u64,
    pub as_json: bool,
}

/// Reads the arguments: a commit, which can be missing, and a file with the number of a line behind its last colon.
pub fn asked<'a>(names: &[&'a str], as_json: bool) -> Result<Asked<'a>, String> {
    let (rev, place) = match *names {
        [rev, place] => (Some(rev), place),
        [place] => (None, place),
        _ => (None, ""),
    };
    let parts = place.rsplit_once(':');
    let parts = parts
        .filter(|(file, line)| !file.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()));
    let parts = parts.and_then(|(file, line)| Some((file, line.parse().ok()?)));
    match parts {
        Some((file, line)) if line > 0 => Ok(Asked {
            rev,
            file,
            line,
            as_json,
        }),
        _ => Err(format!(
            "'{}' names no line: give the file, a colon and the number of the line, counted from 1, such as src/main.c:12.",
            repeated(place)
        )),
    }
}

/// Why it is not known for certain who wrote a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    NoMatch,
    TooShort,
    NotCommitted,
    NoLink,
    /// What a linked session has instead of a transcript.
    Missing(State),
}

impl Reason {
    /// The word of the document (FORMATS section 8).
    fn as_str(self) -> &'static str {
        match self {
            Reason::NoMatch => "no tool call matches",
            Reason::TooShort => "line too short",
            Reason::NotCommitted => "not committed",
            Reason::NoLink => "no link",
            Reason::Missing(State::NotHere) => "transcript not here",
            Reason::Missing(state) => state.as_str(),
        }
    }

    /// The first word of the answer.
    fn result(self) -> &'static str {
        match self {
            Reason::NoMatch | Reason::TooShort => "candidate",
            Reason::NotCommitted | Reason::NoLink | Reason::Missing(_) => "unavailable",
        }
    }
}

/// The states of a session without a transcript here, in the order in which one of them is given as the reason.
const MISSING: [State; 6] = [
    State::NotHere,
    State::NeverCaptured,
    State::Purged,
    State::Scrubbed,
    State::Damaged,
    State::Newer,
];

/// A session that was looked at.
struct Looked {
    facts: SessionFacts,
    content: Content,
    is_linked: bool,
}

impl Looked {
    fn shown(&self) -> Shown<'_> {
        Shown {
            facts: &self.facts,
            content: &self.content,
            is_touched: false,
            // Not said here: it is about the session and not about the line.
            started: None,
        }
    }
}

/// The commit of the line with what is known of its sessions.
struct Blamed {
    commit: Commit,
    sessions: Sessions,
    /// The commit as `show` has it, when a document was asked for.
    document: Option<Json>,
    has_unknown_classes: bool,
    /// Whether the clone ends at the commit, so that the line can be older.
    is_cut: bool,
}

/// What was found in the sessions of a commit.
struct Search {
    /// In the order of their start.
    looked: Vec<Looked>,
    /// The place of the session in `looked`, with its call.
    written: Option<(usize, Rc<Written>)>,
    /// Whether the sessions that the linked ones started are not among them, because the register is too large.
    without_started: bool,
    /// Whether a record that this version cannot read could name one more of them.
    has_unknown: bool,
}

/// Everything that the command says.
struct Found {
    path: String,
    rev: Option<CommitId>,
    line: u64,
    /// None when the line is not committed.
    blamed: Option<Blamed>,
    search: Search,
    /// Why there is no answer for certain. None when there is one.
    reason: Option<Reason>,
}

/// The answer of `gitregister why`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match find(machine, asked, program) {
        Ok(found) => Answer {
            json: match asked.as_json {
                true => page::json(&found, program),
                false => Vec::new(),
            },
            ..Answer::done(page::lines(&found, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Found, String> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    // With the neighbours that a short line is looked for with.
    let around = NEIGHBOURS as u64;
    let first = asked.line.saturating_sub(around).max(1);
    let lines = format!("{first},{}", asked.line.saturating_add(around));
    let question = Question {
        rev: asked.rev,
        file: asked.file,
        lines: vec![&lines],
        words: &WORDS,
    };
    let printed = blame::ask(&mut code, &layout, &question)?;
    let blame = printed.blame(&layout)?;
    let Some((hunk, block)) = line_block(&blame, asked.line) else {
        // Git gives as many lines as there are when the first one of them is there.
        let last = blame.hunks.last();
        let last = last.map_or(0, |hunk| {
            hunk.start.saturating_add(hunk.lines.saturating_sub(1))
        });
        return Err(format!(
            "'{}' has {}, so there is no line {}.",
            repeated(asked.file),
            things(last, "line"),
            digits(asked.line)
        ));
    };
    let mut found = Found {
        path: printed.path.clone(),
        rev: printed.rev.clone(),
        line: asked.line,
        blamed: None,
        search: Search {
            looked: Vec::new(),
            written: None,
            without_started: false,
            has_unknown: false,
        },
        reason: Some(Reason::NotCommitted),
    };
    let Some(commit) = &hunk.commit else {
        return Ok(found);
    };
    let of_store = |error| advice::of_store(&error, program);
    let blamed = blamed(&mut code, &layout, commit, asked.as_json)?;
    let linked = blamed.sessions.answer.sessions.iter();
    let linked: BTreeSet<SessionKey> = linked.map(|one| one.facts.key.clone()).collect();
    if !linked.is_empty() {
        let path = &hunk.original_path;
        let wanted = Wanted {
            path,
            block: &block,
            // Git says it of every commit. No call would be known to be older than one without it.
            committed: printed.committed(commit).unwrap_or_default(),
        };
        let searched = search(code.machine(), &layout, commit, &linked, &wanted);
        let (search, calls) = searched.map_err(of_store)?;
        found.search = search;
        found.search.written = search::last(&mut code, commit, printed.rev.as_ref(), path, calls)?;
    }
    found.reason = reason(&found.search, &block);
    found.blamed = Some(blamed);
    Ok(found)
}

/// What the repository and the ledger say of the commit of the line.
fn blamed(
    code: &mut Code<'_, impl Host>,
    layout: &Layout,
    commit: &CommitId,
    as_json: bool,
) -> Result<Blamed, String> {
    let program = code.program();
    let ids = [commit.clone()];
    let is_cut = blame::ends_at(code, &ids)?;
    let told = code.told(&ids)?;
    let mut entries = Entries::default();
    let depth = match as_json {
        true => Depth::Document(&mut entries),
        false => Depth::Keys,
    };
    let answers = read(code.machine(), layout, &told, false, depth);
    let mut answers = answers.map_err(|error| advice::of_store(&error, program))?;
    let is_here = told.into_iter().next().zip(answers.commits.pop());
    let Some((told, sessions)) = is_here else {
        return Err(
            "the commit that Git blames for the line is not here any more. Run the command again."
                .to_string(),
        );
    };
    let document = as_json.then(|| commit_document(&told.commit, &sessions, &answers));
    Ok(Blamed {
        document,
        commit: told.commit,
        sessions,
        has_unknown_classes: answers.has_unknown_classes,
        is_cut,
    })
}

/// Why it is not certain who wrote the block, or nothing when a call was found.
fn reason(search: &Search, block: &Block<'_>) -> Option<Reason> {
    if search.written.is_some() {
        return None;
    }
    let linked = search.looked.iter().filter(|one| one.is_linked);
    let states: Vec<State> = linked.map(|one| one.shown().state()).collect();
    Some(if states.contains(&State::Here) {
        match block.can_tell() {
            true => Reason::NoMatch,
            false => Reason::TooShort,
        }
    } else {
        let missing = MISSING.into_iter().find(|state| states.contains(state));
        missing.map_or(Reason::NoLink, Reason::Missing)
    })
}

/// Looks for the calls that can have written the block, in the linked sessions and in those that they started. Which of them did
/// is not known yet.
fn search(
    machine: &mut impl Host,
    layout: &Layout,
    commit: &CommitId,
    linked: &BTreeSet<SessionKey>,
    wanted: &Wanted<'_>,
) -> Result<(Search, Vec<Candidate>), StoreError> {
    let mut restarts = 0;
    loop {
        let mut store = open(machine, layout);
        let head = store.ledger_head()?;
        let whole = match &head {
            Some(head) => whole_ledger(&mut store, head)?,
            None => Some(Ledger::new()),
        };
        let without_started = whole.is_none();
        let (ledger, keys) = match (whole, &head) {
            (None, Some(head)) => {
                let ids: Vec<_> = linked.iter().map(|key| key.id().clone()).collect();
                let part = store.read_ledger_part(head, &[], &ids)?;
                (part.ledger, linked.clone())
            }
            (whole, _) => {
                let ledger = whole.unwrap_or_default();
                let states = ledger.sessions();
                let parent =
                    |state: &SessionState| Some((state.session().clone(), state.parent()?.clone()));
                let mut keys = with_started(linked, states.iter().filter_map(parent));
                // A person said of these that they did not work on the commit.
                let pairs = ledger.pairs_of_commit(commit);
                for pair in pairs.iter().filter(|pair| pair.withdrawn()) {
                    keys.remove(pair.session());
                }
                (ledger, keys)
            }
        };
        let facts: Vec<SessionFacts> = keys.iter().map(|key| session_facts(&ledger, key)).collect();
        let found = contents(machine, layout, &Vec::from_iter(&facts))?;
        let looked = facts.into_iter().zip(found);
        let mut looked: Vec<Looked> = looked
            .map(|(facts, content)| Looked {
                is_linked: linked.contains(&facts.key),
                facts,
                content,
            })
            .collect();
        looked.sort_by_cached_key(|one| {
            let start = one
                .shown()
                .body()
                .map(|body| body.started().unwrap_or(body.ended()));
            (start, one.facts.key.clone())
        });
        let calls = match wanted.block.can_tell() {
            true => search::calls(machine, layout, &mut looked, wanted)?,
            false => Vec::new(),
        };
        if let Some(head) = head.filter(|_| restarts < MAX_RESTARTS) {
            let contents: Vec<Content> = looked.iter().map(|one| one.content.clone()).collect();
            if has_moved(machine, layout, &head, &contents)? {
                restarts += 1;
                continue;
            }
        }
        let search = Search {
            looked,
            written: None,
            without_started,
            has_unknown: ledger.unknown_format() > 0,
        };
        return Ok((search, calls));
    }
}
