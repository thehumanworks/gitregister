//! What a forge says of merged requests. Every question only reads, and one without a usable answer ends the command.

use std::collections::{BTreeMap, BTreeSet};

use register_core::forge::question::{
    self, MAX_PAGES, NotUnderstood, PAGE, Part, Request, merged_by, part, read_commits,
    read_numbers, read_project, read_request, read_requests,
};
use register_core::forge::{Project, name};
use register_core::ids::CommitId;
use register_core::record::Forge;
use register_host::Repo;
use register_host::forge::{Answer, Method, ask};

use crate::advice;
use crate::code::not_understood;
use crate::machine::Machine;
use crate::words::digits;

/// What a forge says of a commit.
pub enum Said {
    /// It does not have it, as when it was not pushed.
    NotThere,
    /// It has it, and no merged request has to do with it.
    NoRequest,
    /// A merged request has to do with it and names another commit as the one that was made: it is one of the commits of a
    /// rebase, or of the request itself.
    InRequest,
    Merged(Merged),
}

/// The request that a commit is the merge or squash commit of.
pub struct Merged {
    pub number: u64,
    /// The commits of the request that this one was made from, each once.
    pub origins: Vec<CommitId>,
    /// Whether the request has more commits than the forge lists.
    pub is_cut: bool,
    /// Whether the forge has no list of its commits any more.
    pub is_gone: bool,
    /// Whether it was merged by a rebase, so that only its last commit is an origin.
    pub is_rebase: bool,
    /// Whether the forge could not say how it was merged. Then no commit is taken for an origin.
    pub is_unclear: bool,
}

/// A list that a forge gives page by page.
pub(super) enum List<T> {
    NotThere,
    Items { items: Vec<T>, is_cut: bool },
}

/// The forge of one project.
pub struct Questions<'a, M> {
    pub machine: &'a mut M,
    pub project: &'a Project,
    pub program: &'a str,
    /// Whether the forge has shown that the project is there.
    is_project_there: bool,
    /// What GitHub said of a request. Every commit of a request leads to it.
    requests: BTreeMap<u64, Request>,
}

/// What a forge says of a commit that it does not have. GitHub's documentation has 409 alone.
const NOT_THERE: &[u16] = &[404, 409, 422];

impl<'a, M: Machine> Questions<'a, M> {
    pub fn new(machine: &'a mut M, project: &'a Project, program: &'a str) -> Questions<'a, M> {
        Questions {
            machine,
            project,
            program,
            is_project_there: false,
            requests: BTreeMap::new(),
        }
    }

    /// What the forge says of a commit of this repository: one item, or one for each request that names it as its own.
    pub fn about(&mut self, commit: &CommitId) -> Result<Vec<Said>, String> {
        let requests = match self.project.forge() {
            Forge::GitHub => match self.numbers_of(commit)? {
                Some(numbers) => {
                    let requests = numbers.iter().map(|number| self.request(*number, commit));
                    Some(requests.collect::<Result<Vec<Request>, String>>()?)
                }
                None => None,
            },
            Forge::GitLab => self.of_commit(commit, |answer| read_requests(answer, commit))?,
        };
        let Some(requests) = requests else {
            return Ok(vec![Said::NotThere]);
        };
        let its = merged_by(&requests, commit);
        if its.is_empty() {
            let is_in_one = requests.iter().any(|one| one.is_merged);
            let said = if is_in_one {
                Said::InRequest
            } else {
                Said::NoRequest
            };
            return Ok(vec![said]);
        }
        let merged = its.into_iter().map(|request| self.merged(request, commit));
        merged.map(|merged| merged.map(Said::Merged)).collect()
    }

    /// The numbers of the requests that GitHub associates with a commit, each once, or none when it does not have the commit.
    fn numbers_of(&mut self, commit: &CommitId) -> Result<Option<BTreeSet<u64>>, String> {
        let numbers = self.of_commit(commit, read_numbers)?;
        Ok(numbers.map(BTreeSet::from_iter))
    }

    /// One request of GitHub, asked for once.
    fn request(&mut self, number: u64, like: &CommitId) -> Result<Request, String> {
        if let Some(request) = self.requests.get(&number) {
            return Ok(request.clone());
        }
        let answer = self.get(&self.project.request(number))?;
        self.expect_done(&answer)?;
        let request = read_request(&answer.body, like).ok();
        let request = request.filter(|request| request.number == number);
        let request = request.ok_or_else(|| self.odd())?;
        self.requests.insert(number, request.clone());
        Ok(request)
    }

    /// The list of the requests that the forge associates with a commit, or none when it does not have the commit.
    fn of_commit<T>(
        &mut self,
        commit: &CommitId,
        read: impl Fn(&[u8]) -> Result<Vec<T>, NotUnderstood>,
    ) -> Result<Option<Vec<T>>, String> {
        let project = self.project;
        let question = |page| project.requests_of(commit, page);
        match self.list(question, NOT_THERE, read)? {
            List::Items { is_cut: true, .. } => Err(format!(
                "{} associates more than {} requests with the commit {}, which cannot be right. Check the address of the remote.",
                project.host(),
                digits((MAX_PAGES * PAGE) as u64),
                commit.as_str()
            )),
            List::Items { items, .. } => {
                self.is_project_there = true;
                Ok(Some(items))
            }
            List::NotThere => {
                self.has_project()?;
                Ok(None)
            }
        }
    }

    /// Stops when the forge does not show the project. It says the same of a commit then as of one that it does not have.
    fn has_project(&mut self) -> Result<(), String> {
        if !self.is_project_there {
            let answer = self.get(&self.project.about())?;
            if answer.status == 404 {
                return Err(format!(
                    "{} shows no project {} to this login or token. Check the address of the remote, and that the login or token may read the project.",
                    self.project.host(),
                    self.project.path()
                ));
            }
            self.expect_done(&answer)?;
            // The status can be one that nobody printed.
            read_project(&answer.body).map_err(|NotUnderstood| self.odd())?;
            self.is_project_there = true;
        }
        Ok(())
    }

    /// The commits of a request that `commit` was made from.
    fn merged(&mut self, request: &Request, commit: &CommitId) -> Result<Merged, String> {
        let (project, forge, number) = (self.project, self.project.forge(), request.number);
        let question = |page| project.commits_of(number, page);
        let read = |answer: &[u8]| read_commits(forge, answer, commit);
        let list = self.list(question, &[404], read)?;
        let mut merged = Merged {
            number,
            origins: Vec::new(),
            is_cut: false,
            is_gone: true,
            is_rebase: false,
            is_unclear: false,
        };
        let List::Items { items, is_cut } = list else {
            return Ok(merged);
        };
        for id in items {
            // A request has few commits, and at most 10,000 of them are read.
            if !merged.origins.contains(&id) {
                merged.origins.push(id);
            }
        }
        // A request that was merged had a commit.
        merged.is_gone = merged.origins.is_empty();
        if merged.is_gone {
            return Ok(merged);
        }
        let listed = &merged.origins;
        merged.is_cut = is_cut || request.commit_count(listed) > listed.len() as u64;

        let parents = self.parents(commit)?;
        match part(forge, request, commit, parents.len(), listed) {
            Part::Every => {}
            // `resolve` says that it is the commit itself.
            Part::Itself => merged.origins = vec![commit.clone()],
            Part::Last => merged.is_rebase = true,
            Part::AskParent => {
                for parent in &parents {
                    match self.numbers_of(parent)? {
                        Some(numbers) => merged.is_rebase |= numbers.contains(&number),
                        // It does not have the parent, so it says nothing of a rebase or a squash.
                        None => merged.is_unclear = true,
                    }
                }
            }
        }
        if merged.is_unclear {
            merged.origins.clear();
        } else if merged.is_rebase {
            let last = request.head.clone().ok_or_else(|| self.odd())?;
            merged.origins = vec![last];
        }
        Ok(merged)
    }

    /// The parents of a commit as its object names them, also where a shallow clone ends.
    fn parents(&mut self, commit: &CommitId) -> Result<Vec<CommitId>, String> {
        let args = ["cat-file", "commit", commit.as_str()];
        let output = self.machine.git(Repo::Code, &args, b"");
        let output = output.map_err(|error| advice::of_host(&error, self.program))?;
        let lines = output.stdout.split(|byte| *byte == b'\n');
        let head = lines.take_while(|line| !line.is_empty());
        let parents = head.filter_map(|line| line.strip_prefix(b"parent "));
        let id = |id: &[u8]| CommitId::new(std::str::from_utf8(id).ok()?);
        let parents: Option<Vec<CommitId>> = parents.map(id).collect();
        let parents = parents.filter(|_| output.status == 0);
        parents.ok_or_else(|| not_understood("cat-file"))
    }

    /// All pages of a list, up to the most that are read. A first answer with one of the statuses says that there is none.
    pub(super) fn list<T>(
        &mut self,
        question: impl Fn(usize) -> String,
        not_there: &[u16],
        read: impl Fn(&[u8]) -> Result<Vec<T>, NotUnderstood>,
    ) -> Result<List<T>, String> {
        let mut items = Vec::new();
        for page in 1..=MAX_PAGES {
            let answer = self.get(&question(page))?;
            if page == 1 && not_there.contains(&answer.status) {
                return Ok(List::NotThere);
            }
            self.expect_done(&answer)?;
            let more = read(&answer.body).map_err(|NotUnderstood| self.odd())?;
            let goes_on = question::goes_on(answer.has_next, more.len(), PAGE);
            items.extend(more);
            if !goes_on {
                let is_cut = false;
                return Ok(List::Items { items, is_cut });
            }
        }
        let is_cut = true;
        Ok(List::Items { items, is_cut })
    }

    pub(super) fn get(&mut self, question: &str) -> Result<Answer, String> {
        let answer = ask(self.machine, self.project, Method::Get, question, "");
        answer.map_err(|error| format!("{error}."))
    }

    pub(super) fn expect_done(&self, answer: &Answer) -> Result<(), String> {
        let (host, status) = (self.project.host(), answer.status);
        let why = match status {
            200 => return Ok(()),
            300..=399 => format!(
                "{host} answered with a redirect (status {status}), and none is followed: the project may have another address now. Check the URL of the remote"
            ),
            401 | 403 => format!(
                "{host} refused a question (status {status}). Check that the login or token is valid and may read {}, and that it did not ask too often",
                self.project.path()
            ),
            429 => {
                format!("{host} was asked too often (status {status}). Run the command again later")
            }
            _ => format!(
                "{host} answered a question with status {status}. Run the command again later"
            ),
        };
        Err(format!("{why}."))
    }

    /// The words for an answer that is not what the question asks for.
    pub(super) fn odd(&self) -> String {
        format!(
            "{} gave an answer that gitregister does not understand. Check that it is a {}; 'register.<remote>.forge' says otherwise.",
            self.project.host(),
            name(self.project.forge())
        )
    }
}
