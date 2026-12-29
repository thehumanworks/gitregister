//! `resolve`: which sessions a commit has that no hook could link to it, and the record of them (REQ-LINEAGE-003,
//! REQ-LINEAGE-005).

mod ask;
mod compare;
mod page;
mod printed;

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::ledger::{Ledger, Stored};
use register_core::query::{Standing, session_facts};
use register_core::record::EnvelopeKey;
use register_core::resolve::{Resolution, Statement, gives_candidate, resolve};
use register_host::Layout;

use crate::advice;
use crate::code::{Code, Known, Told};
use crate::link::{now, transaction};
use crate::machine::Machine;
use crate::named::whole_ledger;
use crate::output::Answer;
use crate::place::{enter_store, open};
use crate::show::why_cut;
use crate::words::digits;
use compare::{Comparison, Obstacle};
pub use page::{left_out, list, written};

/// The most commits of one range.
const MAX_COMMITS: usize = 1_000;

/// Why no candidate is looked for in a ledger that is not read whole. It has no period, as the other such sentences.
const TOO_LARGE: &str =
    "No candidates were looked for: the register is too large for its links to be read";

/// The arguments.
pub struct Asked<'a> {
    /// The commits and ranges.
    pub names: Vec<&'a str>,
    /// The commits that the one commit was made from.
    pub from: Option<&'a str>,
    pub write: bool,
    /// Whether every candidate is taken for an origin.
    pub accept: bool,
}

/// The commits that were asked about, and what the command line says of them.
struct Question {
    commits: Vec<Told>,
    from: Option<Vec<CommitId>>,
    /// Whether a range of `commits` can be without some of its commits.
    is_cut: bool,
    /// Whether the range of `from` can be without some of its commits.
    is_from_cut: bool,
    accept: bool,
}

/// What is known of one commit, and what is recorded of it.
struct Decided {
    resolution: Resolution,
    /// Why it could not be compared with any other commit, if so.
    obstacle: Option<Obstacle>,
    /// How many linked commits could not be compared with it.
    uncompared: Vec<(Obstacle, usize)>,
    /// Whether a record of a newer format is about it or a commit that it is compared with.
    has_newer: bool,
}

/// What one ledger says of all of them.
struct Decision {
    commits: Vec<Decided>,
    /// A sentence without its period, when no candidate was looked for.
    not_searched: Option<String>,
    has_unknown_classes: bool,
    /// Those of the sessions to record whose content was purged.
    purged: BTreeSet<SessionKey>,
}

/// Everything that `resolve` says.
struct Found {
    question: Question,
    decision: Decision,
    /// Whether a range can be without some of its commits, and why.
    cut: Option<&'static str>,
}

/// The answer of `gitregister resolve`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match find(machine, asked, program) {
        Ok(found) => Answer {
            json: page::json(&found, asked),
            ..Answer::done(page::lines(&found, asked, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Found, String> {
    // Also `--write` makes no store (ARCHITECTURE section 4.1).
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let (question, cut) = question(&mut code, asked)?;

    // The commits are compared before the lock is taken, because that can take long.
    let mut comparison = Comparison::default();
    let at = now(machine)?;
    let head = open(machine, &layout).ledger_head();
    let head = head.map_err(|error| advice::of_store(&error, program))?;
    let ledger = &At {
        head: head.as_ref(),
        layout: &layout,
        at,
    };
    let mut decision = decide(machine, ledger, &question, &mut comparison, program)?;
    if asked.write {
        decision = transaction(machine, &layout, program, |machine, head, at| {
            let layout = &layout;
            let ledger = &At { head, layout, at };
            let decision = decide(machine, ledger, &question, &mut comparison, program)?;
            let written = decision
                .commits
                .iter()
                .flat_map(|one| &one.resolution.written);
            let records = written.map(|one| one.record.clone()).collect();
            Ok((records, decision))
        })?;
    }
    Ok(Found {
        question,
        decision,
        cut,
    })
}

/// The commits that the arguments name, and why a range of them can be cut.
fn question(
    code: &mut Code<'_, impl Machine>,
    asked: &Asked<'_>,
) -> Result<(Question, Option<&'static str>), String> {
    let mut named = code.all(&asked.names, MAX_COMMITS)?;
    for one in &mut named.commits {
        if one.commit.known == Known::NotAsked {
            // This question makes no Git fetch.
            let found = code.told(std::slice::from_ref(&one.commit.id))?;
            match found.into_iter().next() {
                Some(found) => *one = found,
                None => one.commit.known = Known::Absent,
            }
        }
    }
    let is_range = |name: &&str| name.contains("..");
    let has_range = asked.names.iter().any(is_range);
    let is_cut = named.is_cut || (has_range && code.is_shallow()?);
    let mut lacks_commits = named.is_cut;
    let mut is_from_cut = false;
    let mut from = None;
    if let Some(range) = asked.from {
        if named.commits.len() != 1 {
            return Err(format!(
                "--from says what one commit was made from, and {} are named. Name one commit.",
                digits(named.commits.len() as u64)
            ));
        }
        let found = code.all(&[range], MAX_COMMITS)?;
        is_from_cut = found.is_cut || (is_range(&range) && code.is_shallow()?);
        lacks_commits |= found.is_cut;
        from = Some(found.commits.into_iter().map(|one| one.commit.id).collect());
    }
    // A range is cut because the clone is shallow, or else because it lacks a commit.
    let is_shallow = (is_cut || is_from_cut) && code.is_shallow()?;
    let question = Question {
        commits: named.commits,
        from,
        is_cut,
        is_from_cut,
        accept: asked.accept,
    };
    Ok((question, why_cut(is_shallow, lacks_commits)))
}

/// Which ledger is asked, and at what time.
struct At<'a> {
    /// None for one without a record.
    head: Option<&'a CommitId>,
    layout: &'a Layout,
    at: Time,
}

/// Decides for each commit what is recorded, by one ledger. A preview and a write differ in nothing here.
fn decide(
    machine: &mut impl Machine,
    asked: &At<'_>,
    question: &Question,
    comparison: &mut Comparison,
    program: &str,
) -> Result<Decision, String> {
    let &At { head, layout, at } = asked;
    let mut not_searched = None;
    let (ledger, has_unknown_classes) = read(machine, layout, head, question, program)?;
    let mut linked = BTreeSet::new();
    let targets: Vec<&Told> = question.commits.iter().collect();
    match &ledger {
        Read::Whole(ledger) => {
            linked = commits_with_links(ledger);
            let is_here = |one: &&&Told| one.commit.known.is_here();
            let here = targets.iter().filter(is_here);
            let here: Vec<CommitId> = here.map(|one| one.commit.id.clone()).collect();
            let mut code = Code::new(machine, layout, program)?;
            not_searched = comparison.compare(&mut code, &here, &linked)?;
        }
        Read::Part(_) if question.from.is_none() => not_searched = Some(TOO_LARGE.to_string()),
        Read::Part(_) => {}
    }
    if let Some(why) = not_searched.as_ref().filter(|_| question.accept) {
        return Err(format!(
            "nothing was written. {why}. Or leave out --accept-candidates: then the sessions that the messages name are recorded."
        ));
    }
    let (Read::Whole(ledger) | Read::Part(ledger)) = ledger;
    let mut commits = Vec::new();
    for Told { commit, said, .. } in targets {
        let candidates = comparison.same_as(&commit.id);
        let statement = match &question.from {
            Some(from) => Statement::Range(from),
            None => Statement::Message {
                candidates: &candidates,
                accept: question.accept,
            },
        };
        let others = question.from.as_ref().unwrap_or(&candidates);
        let mut about = others.iter().chain([&commit.id]);
        let has_newer = about.any(|id| ledger.has_unknown_format_of_commit(id));
        let resolution = resolve(&ledger, &commit.id, said, statement, at);
        let resolution = resolution.map_err(|error| {
            format!("a record cannot be made, and nothing was written: {error}. Check that every commit is one of this repository.")
        })?;
        let uncompared = comparison.uncompared_with(&commit.id, &linked);
        commits.push(Decided {
            resolution,
            obstacle: comparison.obstacle(&commit.id),
            uncompared: uncompared.into_iter().collect(),
            has_newer,
        });
    }
    let purged = purged(machine, asked, &ledger, question, &commits, program)?;
    Ok(Decision {
        commits,
        not_searched,
        has_unknown_classes,
        purged,
    })
}

/// Those of the sessions to record whose content was purged. `ledger` is as much of it as the question needed.
fn purged(
    machine: &mut impl Machine,
    at: &At<'_>,
    ledger: &Ledger,
    question: &Question,
    commits: &[Decided],
    program: &str,
) -> Result<BTreeSet<SessionKey>, String> {
    let written = commits.iter().flat_map(|one| &one.resolution.written);
    let written: BTreeSet<&SessionKey> = written.map(|one| &one.session).collect();
    let mut sessions = None;
    if let (Some(_), Some(head), false) = (&question.from, at.head, written.is_empty()) {
        // No message names them, so nothing was read of them.
        let ids: Vec<SessionId> = written.iter().map(|key| key.id().clone()).collect();
        let part = open(machine, at.layout).read_ledger_part(head, &[], &ids);
        sessions = Some(part.map_err(|error| advice::of_store(&error, program))?);
    }
    let ledger = sessions.as_ref().map_or(ledger, |part| &part.ledger);
    let is_purged = |key: &&SessionKey| {
        let standing = session_facts(ledger, key).standing;
        matches!(standing, Standing::Purged { .. })
    };
    Ok(written.into_iter().filter(is_purged).cloned().collect())
}

/// How much of a ledger was read.
enum Read {
    Whole(Ledger),
    /// What is about the commits, those of `--from` and the sessions that the messages name.
    Part(Ledger),
}

/// Reads the ledger as far as the question needs it and the limits let it, and whether it has a class of records that this
/// version does not know.
fn read(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    question: &Question,
    program: &str,
) -> Result<(Read, bool), String> {
    let of_store = |error| advice::of_store(&error, program);
    let is_whole = question.from.is_none();
    let Some(head) = head else {
        let empty = Ledger::new();
        let read = if is_whole {
            Read::Whole(empty)
        } else {
            Read::Part(empty)
        };
        return Ok((read, false));
    };
    let mut store = open(machine, layout);
    if is_whole && let Some(ledger) = whole_ledger(&mut store, head).map_err(of_store)? {
        let mut records = ledger.records_under("");
        let has_unknown_classes =
            records.any(|(_, stored)| matches!(stored, Stored::Unknown { key: None, .. }));
        drop(records);
        return Ok((Read::Whole(ledger), has_unknown_classes));
    }
    let commits = question.commits.iter().map(|one| &one.commit.id);
    let commits = commits.chain(question.from.iter().flatten());
    let commits: Vec<CommitId> = commits.cloned().collect();
    let sessions = question.commits.iter().flat_map(|one| &one.said.sessions);
    let sessions: BTreeSet<&SessionId> = sessions.map(|key| key.id()).collect();
    let sessions: Vec<SessionId> = sessions.into_iter().cloned().collect();
    let part = store.read_ledger_part(head, &commits, &sessions);
    let part = part.map_err(of_store)?;
    Ok((Read::Part(part.ledger), part.has_unknown_classes))
}

/// The commits that can be a candidate for one with an equal patch, and those that may be one because a newer version recorded
/// something of them.
fn commits_with_links(ledger: &Ledger) -> BTreeSet<CommitId> {
    let pairs = ledger.pairs();
    let linked = pairs.iter().filter(|pair| gives_candidate(pair));
    let mut commits: BTreeSet<CommitId> = linked.map(|pair| pair.commit().clone()).collect();
    commits.extend(
        ledger
            .records_under("")
            .filter_map(|(_, stored)| match stored {
                Stored::Unknown {
                    key: Some(EnvelopeKey::Commit(id)),
                    ..
                } => Some(id.clone()),
                _ => None,
            }),
    );
    commits
}
