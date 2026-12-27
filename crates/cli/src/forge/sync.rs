//! `forge sync`: the sessions of merge and squash commits, through the requests that made them (REQ-LINEAGE-004).
//!
//! The forge is asked first, without a lock, and nothing is written when a question fails. Then the ledger gets one commit, by
//! the transaction of `resolve --write`.

use std::collections::BTreeSet;

use register_core::forge::Project;
use register_core::ids::{CommitId, Time};
use register_core::ledger::Ledger;
use register_core::message;
use register_core::record::Record;
use register_core::resolve::{Resolution, Statement, resolve};
use register_host::Layout;

use super::Asked;
use super::ask::{Questions, Said};
use crate::advice;
use crate::code::{Code, Commit, Known};
use crate::link::{now, transaction};
use crate::machine::Machine;
use crate::place::open;
use crate::show::why_cut;
use crate::words::repeated;

/// The most commits of one range. Each is a question.
const MAX_COMMITS: usize = 1_000;

/// Everything that `forge sync` says.
pub struct Found {
    pub project: Project,
    /// How many commits the forge was asked about.
    pub asked: usize,
    /// Those of them that have no link that counts, with an item for each request that names one as its own.
    pub commits: Vec<One>,
    /// How many commits have a link that counts already, also one that came while the forge was asked.
    pub linked: usize,
    /// Why the range can be without some of its commits, if it can.
    pub cut: Option<&'static str>,
    pub has_unknown_classes: bool,
}

/// A commit, what the forge says of it and what is recorded.
pub struct One {
    pub commit: Commit,
    pub said: Said,
    pub resolution: Resolution,
}

/// What one ledger makes of the answers of the forge.
struct Decision {
    /// In the order of the commits. None for one that has a link that counts by now.
    resolutions: Vec<Option<Resolution>>,
    has_unknown_classes: bool,
}

pub fn find(
    machine: &mut impl Machine,
    layout: &Layout,
    project: &Project,
    asked: &Asked<'_>,
    program: &str,
) -> Result<Found, String> {
    let (commits, cut) = commits(machine, layout, asked.range, program)?;
    let at = now(machine)?;
    let head = open(machine, layout).ledger_head();
    let head = head.map_err(|error| advice::of_store(&error, program))?;
    let ids: Vec<CommitId> = commits.iter().map(|one| one.id.clone()).collect();
    let (ledger, _) = read(machine, layout, head.as_ref(), &ids, program)?;
    let (linked, unlinked): (Vec<Commit>, Vec<Commit>) = commits
        .into_iter()
        .partition(|commit| is_linked(&ledger, commit));

    let mut questions = Questions::new(&mut *machine, project, program);
    let mut told = Vec::new();
    let asked_about = unlinked.len();
    for commit in unlinked {
        let said = questions.about(&commit.id);
        // The events of the hooks can have been recorded before.
        let said = said.map_err(|why| format!("{why} No link of a request was recorded."))?;
        told.extend(said.into_iter().map(|said| (commit.clone(), said)));
    }

    let mut decision = decide(machine, layout, head.as_ref(), at, project, &told, program)?;
    let mut resolutions = decision.resolutions.iter().flatten();
    let has_new = resolutions.any(|one| !one.written.is_empty());
    if has_new && !asked.is_dry {
        decision = transaction(machine, layout, program, |machine, head, at| {
            let decision = decide(machine, layout, head, at, project, &told, program)?;
            let resolutions = decision.resolutions.iter().flatten();
            let written = resolutions.flat_map(|one| &one.written);
            let records: Vec<Record> = written.map(|one| one.record.clone()).collect();
            Ok((records, decision))
        })?;
    }
    let (mut commits, mut linked_since) = (Vec::new(), BTreeSet::new());
    for ((commit, said), resolution) in told.into_iter().zip(decision.resolutions) {
        match resolution {
            Some(resolution) => commits.push(One {
                commit,
                said,
                resolution,
            }),
            None => {
                linked_since.insert(commit.id);
            }
        }
    }
    Ok(Found {
        project: project.clone(),
        asked: asked_about,
        commits,
        linked: linked.len() + linked_since.len(),
        cut,
        has_unknown_classes: decision.has_unknown_classes,
    })
}

/// Whether a commit has a link that counts. The forge is not needed for it.
fn is_linked(ledger: &Ledger, commit: &Commit) -> bool {
    let pairs = ledger.pairs_of_commit(&commit.id);
    pairs.iter().any(|pair| !pair.links().is_empty())
}

/// The commits of the range, and why it can be without some of them. All of them are here: whether one is a merge commit is
/// read from it.
fn commits(
    machine: &mut impl Machine,
    layout: &Layout,
    range: &str,
    program: &str,
) -> Result<(Vec<Commit>, Option<&'static str>), String> {
    let mut code = Code::new(machine, layout, program)?;
    let named = code.all(&[range], MAX_COMMITS)?;
    let mut commits = Vec::new();
    for one in named.commits {
        let commit = match one.commit.known {
            Known::Here { .. } | Known::Unread => Some(one.commit),
            Known::Absent => None,
            Known::NotAsked => {
                // This question makes no Git fetch.
                let found = code.told(std::slice::from_ref(&one.commit.id))?;
                found.into_iter().next().map(|found| found.commit)
            }
        };
        commits.push(commit.ok_or_else(|| {
            format!(
                "the commit '{}' is not in this clone. Get it with 'git fetch', then run the command again.",
                repeated(range)
            )
        })?);
    }
    let is_shallow = range.contains("..") && code.is_shallow()?;
    Ok((commits, why_cut(is_shallow, named.is_cut)))
}

/// What a ledger has about these commits, and whether it has a class of records that this version does not know.
fn read(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    commits: &[CommitId],
    program: &str,
) -> Result<(Ledger, bool), String> {
    let Some(head) = head else {
        return Ok((Ledger::new(), false));
    };
    let part = open(machine, layout).read_ledger_part(head, commits, &[]);
    let part = part.map_err(|error| advice::of_store(&error, program))?;
    Ok((part.ledger, part.has_unknown_classes))
}

/// Decides for each commit what is recorded, by the ledger at `head`. A dry run and a write differ in nothing here.
fn decide(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    at: Time,
    project: &Project,
    told: &[(Commit, Said)],
    program: &str,
) -> Result<Decision, String> {
    let mut about: Vec<CommitId> = Vec::new();
    for (commit, said) in told {
        about.push(commit.id.clone());
        if let Said::Merged(merged) = said {
            about.extend(merged.origins.iter().cloned());
        }
    }
    let (ledger, has_unknown_classes) = read(machine, layout, head, &about, program)?;
    // What the message names is for `resolve`.
    let no_message = message::Said::default();
    let resolutions = told.iter().map(|(commit, said)| {
        if is_linked(&ledger, commit) {
            return Ok(None);
        }
        let (number, commits) = match said {
            Said::Merged(merged) => (merged.number, &merged.origins[..]),
            Said::NotThere | Said::NoRequest | Said::InRequest => (0, &[][..]),
        };
        let statement = Statement::Request {
            forge: project.forge(),
            number,
            commits,
        };
        let resolution = resolve(&ledger, &commit.id, &no_message, statement, at);
        resolution.map(Some).map_err(|error| {
            format!("a record cannot be made, and nothing was written: {error}. Check the clock of this machine.")
        })
    });
    Ok(Decision {
        resolutions: resolutions.collect::<Result<_, String>>()?,
        has_unknown_classes,
    })
}
