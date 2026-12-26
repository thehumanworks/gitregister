//! Commits of the user's repository: how a person names them, and what Git says about them. Everything here only reads, and
//! none of it makes Git fetch (ARCHITECTURE section 7.3).

mod walk;

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_core::message::{self, Said};
#[cfg(test)]
pub use register_host::transport::PARTIAL;
use register_host::transport::is_partial_clone;
use register_host::{GitVersion, Host, HostError, Layout, ObjectFormat, Repo};
use register_render::shown;

use crate::advice;
use crate::words::{digits, repeated};

/// The oldest Git that knows `GIT_NO_LAZY_FETCH`, which the host sets.
const NEVER_FETCHES: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

/// Whether Git would ask a remote for objects that are not here: only a partial clone lacks some that it could fetch, and
/// only an older Git would do it.
pub fn can_fetch(host: &mut impl Host, layout: &Layout) -> Result<bool, HostError> {
    if layout.git_version >= NEVER_FETCHES {
        return Ok(false);
    }
    is_partial_clone(host)
}

/// A commit as a query speaks of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    pub known: Known,
}

/// What the repository says about a commit.
pub type Known = shown::Known<String>;

/// A commit with what its message says. That is nothing for one that is not here.
pub struct Told {
    pub commit: Commit,
    pub said: Said,
}

/// The commits that several names name.
pub struct Named {
    pub commits: Vec<Told>,
    /// Whether this clone lacks a commit of a range, so that it and those behind it are not among them.
    pub is_cut: bool,
}

/// What is asked about a commit, for [`told`].
const WITH_MESSAGE: &str = "--format=%H%x00%s%x00%B%x00";
const WITHOUT_MESSAGE: &str = "--format=%H%x00%s%x00%x00";

/// With this `rev-list` does not fetch, however old it is, and a newer one goes on past a commit that is not here.
const NO_FETCH: &str = "--missing=allow-any";

/// The commits that arguments name.
pub struct Code<'m, H> {
    machine: &'m mut H,
    layout: &'m Layout,
    program: &'m str,
    can_fetch: bool,
}

impl<'m, H: Host> Code<'m, H> {
    pub fn new(
        machine: &'m mut H,
        layout: &'m Layout,
        program: &'m str,
    ) -> Result<Code<'m, H>, String> {
        let can_fetch = can_fetch(machine, layout);
        let can_fetch = can_fetch.map_err(|error| advice::of_host(&error, program))?;
        Ok(Code {
            machine,
            layout,
            program,
            can_fetch,
        })
    }

    /// The machine, for what is not about the user's commits.
    pub fn machine(&mut self) -> &mut H {
        self.machine
    }

    /// The name that the program was called by.
    pub fn program(&self) -> &'m str {
        self.program
    }

    /// Why something needs a Git that can be told not to fetch, if this one cannot and could fetch something.
    pub fn would_fetch(&self, what: &str) -> Option<String> {
        self.can_fetch.then(|| {
            format!(
                "{what}: this is a partial clone, and Git {} would fetch what it lacks. Install Git {NEVER_FETCHES} or later",
                self.layout.git_version
            )
        })
    }

    /// The one commit that `name` names.
    pub fn one(&mut self, name: &str) -> Result<Commit, String> {
        let found = self.find(name)?.ok_or_else(|| no_commit(name))?;
        Ok(found.commit)
    }

    /// The commits that `names` name, in their order and each once. A name can also be a range, of at most `limit`
    /// commits.
    pub fn all(&mut self, names: &[&str], limit: usize) -> Result<Named, String> {
        let mut commits = Vec::new();
        let mut is_cut = false;
        for name in names {
            match self.find(name)? {
                Some(one) => commits.push(one),
                None if name.contains("..") => {
                    let mut walk = self.walk(name)?;
                    let mut found = Vec::new();
                    while !walk.is_over && found.len() <= limit {
                        let more = limit.saturating_add(1).saturating_sub(found.len());
                        let ids = self.next(&mut walk, more)?;
                        found.extend(self.read(&mut walk, &ids)?);
                    }
                    if found.len() > limit {
                        return Err(format!(
                            "'{}' has {} commits, and at most {} are shown at once. Name a shorter range.",
                            repeated(name),
                            digits(self.count(&walk)?),
                            digits(limit as u64)
                        ));
                    }
                    commits.extend(found);
                    is_cut |= walk.is_cut;
                }
                None => return Err(no_commit(name)),
            }
        }
        let mut seen = BTreeSet::new();
        commits.retain(|one: &Told| seen.insert(one.commit.id.clone()));
        Ok(Named { commits, is_cut })
    }

    /// The first of these commits, up to one that is not here.
    pub fn told(&mut self, ids: &[CommitId]) -> Result<Vec<Told>, String> {
        let asked: String = ids.iter().map(|id| format!("{}\n", id.as_str())).collect();
        let args = [
            "rev-list",
            "--no-walk=unsorted",
            "--ignore-missing",
            NO_FETCH,
            "--no-commit-header",
            "--encoding=UTF-8",
            WITH_MESSAGE,
            "--stdin",
        ];
        let half = ids.len() / 2;
        let output = match self.machine.git(Repo::Code, &args, asked.as_bytes()) {
            Err(HostError::OutputTooLarge { .. }) if half > 0 => {
                let (first, rest) = ids.split_at(half);
                let mut found = self.told(first)?;
                if found.len() == half {
                    found.extend(self.told(rest)?);
                }
                return Ok(found);
            }
            output => output.map_err(|error| advice::of_host(&error, self.program))?,
        };
        if output.status == 0 {
            let mut found = told(&output.stdout).ok_or_else(|| not_understood("rev-list"))?;
            let pairs = found.iter().zip(ids);
            let here = pairs
                .take_while(|(told, id)| told.commit.id == **id)
                .count();
            found.truncate(here);
            return Ok(found);
        }
        // A commit-graph lists commits whose objects are gone, and a newer Git fails when it comes to one.
        let here = match self.can_fetch {
            true => ids.len(),
            false => {
                let found = self.objects(ids.iter().map(|id| id.as_str().to_string()))?;
                found.iter().take_while(|one| one.is_some()).count()
            }
        };
        match ids.split_at(here) {
            (_, []) => Err(self.failed("rev-list", output.status)),
            ([], _) => Ok(Vec::new()),
            (here, _) => self.told(here),
        }
    }

    /// The commits that `rev-list` gives for a range, of which those that change one of `paths` when there are any. When
    /// they are more than `limit` it is how many there are.
    ///
    /// A range is one argument, of any form that names commits for Git: `A`, `A..B`, `A..`, `..B`, `A...B`, `^A`, `A^@`,
    /// `A^!`, `A^-`. Each name in it has to lead to a commit.
    pub fn range(
        &mut self,
        range: &str,
        paths: &[&str],
        limit: usize,
    ) -> Result<Result<Vec<Commit>, u64>, String> {
        let what = "the commits that change a path cannot be looked for here";
        if let Some(problem) = self.would_fetch(what).filter(|_| !paths.is_empty()) {
            return Err(format!("{problem}, or leave out --path."));
        }
        let mut names = Vec::new();
        for path in paths {
            names.push(self.pathspec(path)?);
        }
        if is_never_asked(range) {
            return Err(no_commit(range));
        }
        let refused = || cannot_list(range, !names.is_empty());
        let most = format!("--max-count={}", limit.saturating_add(1));
        let commits = self.described(&[&most, WITHOUT_MESSAGE], range, &names)?;
        let commits = commits.ok_or_else(refused)?;
        let ends = self.ends(range)?;
        // Nothing is listed for a range without a name, such as the parents of the first commit.
        if ends.is_empty() && !commits.is_empty() {
            return Err(not_understood("rev-parse"));
        }
        if self.commits_of(&ends)?.is_none() {
            return Err(no_commit(range));
        }
        if commits.len() <= limit {
            return Ok(Ok(commits.into_iter().map(|one| one.commit).collect()));
        }
        let count = self
            .rev_list(&["--count"], range, &names)?
            .ok_or_else(refused)?;
        let count = String::from_utf8_lossy(&count).trim_end().parse();
        let count = count.map_err(|_| not_understood("rev-list"))?;
        Ok(Err(count))
    }

    /// The ID of each of these objects, or none for one that is not here or does not lead to what its name asks for.
    pub fn objects(
        &mut self,
        names: impl Iterator<Item = String>,
    ) -> Result<Vec<Option<CommitId>>, String> {
        let names = Vec::from_iter(names);
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let asked: String = names.iter().map(|name| format!("{name}\n")).collect();
        let printed = self.answer("cat-file", &["--batch-check"], asked.as_bytes())?;
        let mut lines = printed.split_terminator('\n');
        // `<name> missing`, or `<id> <kind> <size>`.
        let object = |name: &String| {
            let line = lines.next()?;
            if line.strip_suffix(" missing") == Some(name) {
                return Some(None);
            }
            let mut words = line.split(' ');
            let (id, _, size) = (words.next()?, words.next()?, words.next()?);
            let is_right = size.parse::<u64>().is_ok() && words.next().is_none();
            CommitId::new(id).filter(|_| is_right).map(Some)
        };
        let found: Option<Vec<Option<CommitId>>> = names.iter().map(object).collect();
        let found = found.filter(|_| lines.next().is_none());
        found.ok_or_else(|| not_understood("cat-file"))
    }

    /// Whether the repository lacks the older commits, so that a range can end before its end.
    pub fn is_shallow(&mut self) -> Result<bool, String> {
        let printed = self.answer("rev-parse", &["--is-shallow-repository"], b"")?;
        match printed.as_str() {
            "true\n" => Ok(true),
            "false\n" => Ok(false),
            _ => Err(not_understood("rev-parse")),
        }
    }

    /// The commits that `rev-list` gives, with their subject lines, or none when it does not take the names. One of the
    /// options says whether the messages are read too.
    fn described(
        &mut self,
        options: &[&str],
        range: &str,
        paths: &[String],
    ) -> Result<Option<Vec<Told>>, String> {
        let options = [options, &["--no-commit-header", "--encoding=UTF-8"]].concat();
        let Some(printed) = self.rev_list(&options, range, paths)? else {
            return Ok(None);
        };
        let found = told(&printed).map(Some);
        found.ok_or_else(|| not_understood("rev-list"))
    }

    fn rev_list(
        &mut self,
        options: &[&str],
        range: &str,
        paths: &[String],
    ) -> Result<Option<Vec<u8>>, String> {
        let mut args = vec!["rev-list"];
        args.extend(options);
        args.extend(["--end-of-options", range, "--"]);
        args.extend(paths.iter().map(String::as_str));
        let (status, printed) = self.ask(&args, b"")?;
        Ok((status == 0).then_some(printed))
    }

    /// A path as the user means it: from where the program was started, and without the signs that Git gives a meaning.
    fn pathspec(&self, path: &str) -> Result<String, String> {
        if self.layout.worktree.is_none() {
            return Ok(format!(":(literal){path}"));
        }
        let path = self.machine.absolute(path);
        let path = path.map_err(|error| advice::of_host(&error, self.program))?;
        Ok(format!(":(literal){path}"))
    }

    /// The commit that a name stands for, if it stands for one. A whole ID needs no commit to be here.
    pub fn find(&mut self, name: &str) -> Result<Option<Told>, String> {
        if is_never_asked(name) {
            return Ok(None);
        }
        let is_whole = match self.layout.object_format {
            ObjectFormat::Sha1 => name.len() == 40,
            ObjectFormat::Sha256 => name.len() == 64,
        };
        let whole = CommitId::new(&name.to_ascii_lowercase()).filter(|_| is_whole);
        if let Some(id) = whole {
            let untold = |id, known| {
                let (commit, said) = (Commit { id, known }, Said::default());
                Ok(Some(Told { commit, said }))
            };
            if self.can_fetch {
                return untold(id, Known::NotAsked);
            }
            if self.objects([id.as_str().to_string()].into_iter())? == [None] {
                return untold(id, Known::Absent);
            }
        }
        // A tag leads to a commit, and a tree does not.
        let mut name = format!("{name}^{{commit}}");
        if name.contains("..") {
            // `rev-list` would take it for a range, and it can also be the text of `:/fix..`.
            let args = ["rev-parse", "--verify", "--end-of-options", &name];
            let (status, printed) = self.ask(&args, b"")?;
            if status != 0 {
                return Ok(None);
            }
            name = String::from_utf8_lossy(&printed).trim_end().to_string();
        }
        let options = ["--no-walk", NO_FETCH, WITH_MESSAGE];
        let found = self.described(&options, &name, &[])?;
        let mut found = found.unwrap_or_default().into_iter();
        // A name with `^` before it stands for no commit.
        Ok(found.next().filter(|_| found.len() == 0))
    }

    /// What a command printed that has to succeed. Whatever one that failed printed is no answer.
    pub fn answer(
        &mut self,
        operation: &'static str,
        args: &[&str],
        stdin: &[u8],
    ) -> Result<String, String> {
        match self.ask(&[&[operation], args].concat(), stdin)? {
            (0, printed) => Ok(String::from_utf8_lossy(&printed).into_owned()),
            (status, _) => Err(self.failed(operation, status)),
        }
    }

    fn failed(&self, operation: &'static str, status: i32) -> String {
        advice::of_host(&HostError::GitFailed { operation, status }, self.program)
    }

    /// The exit status of a command and what it printed.
    pub fn ask(&mut self, args: &[&str], stdin: &[u8]) -> Result<(i32, Vec<u8>), String> {
        let output = self.machine.git(Repo::Code, args, stdin);
        let output = output.map_err(|error| advice::of_host(&error, self.program))?;
        Ok((output.status, output.stdout))
    }
}

/// Reads the commits that `rev-list` prints in one of the formats above. Only a NUL separates them for certain: a subject
/// line has no line feed, but it can have what other programs take for the end of a line, and a message can have anything.
fn told(printed: &[u8]) -> Option<Vec<Told>> {
    let mut found = Vec::new();
    let mut rest = printed;
    while !rest.is_empty() {
        let mut fields = rest.splitn(4, |byte| *byte == 0);
        let (id, subject) = (fields.next()?, fields.next()?);
        let (message, after) = (fields.next()?, fields.next()?);
        let subject = String::from_utf8_lossy(subject).into_owned();
        let commit = Commit {
            id: CommitId::new(std::str::from_utf8(id).ok()?)?,
            known: Known::Here { subject },
        };
        let said = message::read(message);
        found.push(Told { commit, said });
        rest = after.strip_prefix(b"\n")?;
    }
    Some(found)
}

/// Whether a name or a range from input is one that Git is never asked for, because Git knows nothing of such a name and what
/// begins with a dash could be taken for an option (ARCHITECTURE section 7.2). No argument of a program can have a NUL.
fn is_never_asked(name: &str) -> bool {
    name.starts_with('-') || name.contains('\0')
}

fn cannot_list(range: &str, has_paths: bool) -> String {
    let paths = match has_paths {
        true => ", and that each path is inside this repository",
        false => "",
    };
    format!(
        "Git cannot list the commits of '{}'. Check with 'git log' that it names commits{paths}.",
        repeated(range)
    )
}

fn no_commit(name: &str) -> String {
    format!(
        "'{}' names no commit of this repository. Look for it with 'git log --all --oneline'.",
        repeated(name)
    )
}

pub fn not_understood(operation: &str) -> String {
    format!(
        "'git {operation}' gave an answer that gitregister does not understand. Check that 'git version' is a released version."
    )
}
