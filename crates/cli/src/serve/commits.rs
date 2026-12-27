//! The pages of commits. They are chosen as `log --agent-only` chooses them, and have what `show` says of each.

use std::collections::BTreeMap;

use register_adapters::Moment;
use register_core::http::{COMMITS_A_PAGE, List, OPEN_THE_ADDRESS};
use register_core::ids::CommitId;
use register_host::{Host, Layout};
use register_render::html::viewer::{self, Author, Linked, Register, commit_page, commits_page};

use super::{Problem, waiting};
use crate::advice;
use crate::code::{Code, Known, Told, not_understood};
use crate::machine::Machine;
use crate::place::enter_store;
use crate::show::{Answers, Depth, Entries, Sessions, read};

/// How many commits are read before it is looked which of them have sessions.
const AT_ONCE: usize = 1_000;

/// The commits of a page.
struct Chosen {
    commits: Vec<Told>,
    has_more: bool,
    /// Whether the clone lacks one of them.
    is_cut: bool,
}

/// The page of a list of commits.
pub fn list(machine: &mut impl Machine, list: &List, program: &str) -> Result<Vec<u8>, Problem> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let is_shallow = code.is_shallow()?;
    let chosen = match start(&mut code, list)? {
        Some(start) => choose(&mut code, &layout, &start, list, program)?,
        // Nothing was committed yet.
        None => Chosen {
            commits: Vec::new(),
            has_more: false,
            is_cut: false,
        },
    };
    let about = About::of(&mut code, &layout, &chosen.commits, program)?;
    let commits: Vec<viewer::Commit<'_>> = about.commits(&chosen.commits).collect();
    let page = viewer::Commits {
        list,
        commits: &commits,
        has_more: chosen.has_more,
        is_cut: is_shallow || chosen.is_cut,
    };
    written(|out| commits_page(&page, about.register, out))
}

/// The page of one commit.
pub fn one(machine: &mut impl Machine, id: &CommitId, program: &str) -> Result<Vec<u8>, Problem> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let found = code.find(id.as_str())?;
    let found = [found.ok_or_else(|| no_commit("The ID in the address"))?];
    let about = About::of(&mut code, &layout, &found, program)?;
    let commits: Vec<viewer::Commit<'_>> = about.commits(&found).collect();
    let [commit] = commits.as_slice() else {
        return Err(no_commit("The ID in the address"));
    };
    written(|out| commit_page(commit, about.register, out))
}

/// The commit that a list starts from, or none in a repository without a commit.
fn start(code: &mut Code<'_, impl Machine>, list: &List) -> Result<Option<CommitId>, Problem> {
    let Some(rev) = list.rev() else {
        return Ok(code.find("HEAD")?.map(|found| found.commit.id));
    };
    let found = match std::str::from_utf8(rev) {
        Ok(rev) => code.find(rev)?,
        Err(_) => None,
    };
    let found = found.filter(|found| found.commit.known != Known::Absent);
    let found = found.ok_or_else(|| no_commit("What 'rev' says in the address"))?;
    Ok(Some(found.commit.id))
}

/// The words name what was asked for by its place: a name can be private, and an answer can be passed on.
fn no_commit(what: &str) -> Problem {
    Problem::NotFound(format!(
        "{what} names no commit of this repository. Look for it with 'git log --all --oneline'. {OPEN_THE_ADDRESS}"
    ))
}

/// Goes from a commit to the older ones until there are enough for a page and one more.
fn choose<M: Machine>(
    code: &mut Code<'_, M>,
    layout: &Layout,
    start: &CommitId,
    list: &List,
    program: &str,
) -> Result<Chosen, Problem> {
    let mut walk = code.walk(start.as_str())?;
    let mut to_pass = list.after();
    let mut chosen = Vec::new();
    while !walk.is_over && chosen.len() <= COMMITS_A_PAGE {
        // Nobody knows how many of them have sessions, or where the page before ended.
        let most = match list.all() && to_pass.is_none() {
            true => COMMITS_A_PAGE + 1 - chosen.len(),
            false => usize::MAX,
        };
        let ids = code.next(&mut walk, most)?;
        for ids in ids.chunks(AT_ONCE) {
            let mut commits = code.read(&mut walk, ids)?;
            let is_whole = commits.len() == ids.len();
            if let Some(after) = to_pass {
                let place = commits.iter().position(|one| one.commit.id == *after);
                match place {
                    Some(place) => {
                        commits.drain(..=place);
                        to_pass = None;
                    }
                    None => commits.clear(),
                }
            }
            if !list.all() {
                commits = with_sessions(code.machine(), layout, commits, program)?;
            }
            chosen.extend(commits);
            // After one that is not here the walk goes on in another way.
            if chosen.len() > COMMITS_A_PAGE || !is_whole {
                break;
            }
        }
    }
    if to_pass.is_some() {
        return Err(Problem::NotFound(format!(
            "The commit that 'after' names in the address is not among these commits any more. {OPEN_THE_ADDRESS}"
        )));
    }
    let has_more = chosen.len() > COMMITS_A_PAGE;
    chosen.truncate(COMMITS_A_PAGE);
    Ok(Chosen {
        commits: chosen,
        has_more,
        is_cut: walk.is_cut,
    })
}

/// Those of these commits that have a session, linked or named, and those that can have one of which only a newer version
/// knows, or whose message cannot be read.
fn with_sessions(
    host: &mut impl Host,
    layout: &Layout,
    commits: Vec<Told>,
    program: &str,
) -> Result<Vec<Told>, Problem> {
    if commits.is_empty() {
        return Ok(commits);
    }
    let answers = read(host, layout, &commits, false, Depth::Keys);
    let answers = answers.map_err(|error| advice::of_store(&error, program))?;
    let has_one = |one: &Sessions| {
        !one.answer.sessions.is_empty()
            || !one.named.is_empty()
            || one.answer.newer_format
            || one.is_unread
    };
    let commits = commits.into_iter().zip(&answers.commits);
    let commits = commits.filter(|(_, sessions)| has_one(sessions));
    Ok(commits.map(|(told, _)| told).collect())
}

/// Who made a commit, and when.
struct Made {
    by: String,
    at: Option<Moment>,
}

/// What the pages say about some commits.
struct About {
    answers: Answers,
    made: BTreeMap<CommitId, Made>,
    register: Register,
}

impl About {
    fn of<M: Machine>(
        code: &mut Code<'_, M>,
        layout: &Layout,
        commits: &[Told],
        program: &str,
    ) -> Result<About, Problem> {
        let mut entries = Entries::default();
        let depth = Depth::Document(&mut entries);
        let answers = read(code.machine(), layout, commits, false, depth);
        let answers = answers.map_err(|error| advice::of_store(&error, program))?;
        let register = Register {
            waiting: waiting(code.machine(), layout, program)?,
            has_unknown_classes: answers.has_unknown_classes,
        };
        Ok(About {
            made: made(code, commits)?,
            answers,
            register,
        })
    }

    /// The commits as the pages take them.
    fn commits<'a>(&'a self, told: &'a [Told]) -> impl Iterator<Item = viewer::Commit<'a>> {
        let both = told.iter().zip(&self.answers.commits);
        both.map(|(Told { commit, .. }, sessions)| {
            let linked = sessions.answer.sessions.iter().filter_map(|session| {
                let read = self.answers.sessions.get(&session.facts.key)?;
                let content = read.content.borrowed();
                Some(Linked { session, content })
            });
            let made = self.made.get(&commit.id);
            viewer::Commit {
                id: &commit.id,
                known: commit.known.borrowed(),
                author: made.map(|made| Author {
                    name: &made.by,
                    at: made.at,
                }),
                sessions: linked.collect(),
                withdrawn: sessions.withdrawn,
                named: &sessions.named,
                names_more: sessions.names_more,
                newer_format: sessions.answer.newer_format,
            }
        })
    }
}

/// Who made those of these commits that are here. The commands do not say it, so they do not ask.
fn made<M: Machine>(
    code: &mut Code<'_, M>,
    commits: &[Told],
) -> Result<BTreeMap<CommitId, Made>, Problem> {
    let here = commits.iter().map(|one| &one.commit);
    let here = here.filter(|commit| commit.known.is_here());
    let asked: String = here
        .map(|commit| format!("{}\n", commit.id.as_str()))
        .collect();
    if asked.is_empty() {
        return Ok(BTreeMap::new());
    }
    let args = [
        "--no-walk=unsorted",
        "--ignore-missing",
        // An older Git does not fetch then either.
        "--missing=allow-any",
        "--no-commit-header",
        "--encoding=UTF-8",
        "--format=%H%x00%an <%ae>%x00%at",
        "--stdin",
    ];
    let printed = code.answer("rev-list", &args, asked.as_bytes())?;
    // Git takes no line feed and no NUL in a name.
    let made = printed.split_terminator('\n').map(|line| {
        let mut fields = line.split('\0');
        let (id, by, at) = (fields.next()?, fields.next()?, fields.next()?);
        let at = at.parse().ok().and_then(Moment::from_seconds);
        let by = by.to_string();
        Some((CommitId::new(id)?, Made { by, at }))
    });
    let made: Option<BTreeMap<CommitId, Made>> = made.collect();
    Ok(made.ok_or_else(|| not_understood("rev-list"))?)
}

/// The bytes of a page.
pub fn written(page: impl FnOnce(&mut String) -> std::fmt::Result) -> Result<Vec<u8>, Problem> {
    let mut out = String::new();
    // A string takes all that is written to it.
    page(&mut out).map_err(|error| Problem::Unavailable(error.to_string()))?;
    Ok(out.into_bytes())
}
