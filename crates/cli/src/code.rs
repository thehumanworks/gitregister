//! Commits of the user's repository: how a person names them, and what Git says about them. Everything here only reads, and
//! none of it makes Git fetch (ARCHITECTURE section 7.3).

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_host::{GitVersion, Host, HostError, Layout, ObjectFormat, Repo};

use crate::advice;
use crate::words::{digits, repeated};

/// The oldest Git that knows `GIT_NO_LAZY_FETCH`, which the host sets.
const NEVER_FETCHES: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

/// The keys of the configuration that only a partial clone has.
pub const PARTIAL: &str = r"^(extensions\.partialclone|remote\..*\.(promisor|partialclonefilter))$";

/// Whether Git would ask a remote for objects that are not here: only a partial clone lacks some that it could fetch, and
/// only an older Git would do it.
pub fn can_fetch(host: &mut impl Host, layout: &Layout) -> Result<bool, HostError> {
    if layout.git_version >= NEVER_FETCHES {
        return Ok(false);
    }
    let output = host.git(Repo::Code, &["config", "--get-regexp", PARTIAL], b"")?;
    match output.status {
        0 => Ok(true),
        // There is no such key.
        1 => Ok(false),
        status => Err(HostError::GitFailed {
            operation: "config",
            status,
        }),
    }
}

/// A commit as a query speaks of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    pub known: Known,
}

/// What the repository says about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// It is here, with this subject line.
    Here { subject: String },
    /// The repository does not have it, as a shallow clone does not have the older ones.
    Absent,
    /// It was not looked up, because Git could have fetched it.
    NotAsked,
}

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

    /// The one commit that `name` names.
    pub fn one(&mut self, name: &str) -> Result<Commit, String> {
        self.find(name)?.ok_or_else(|| no_commit(name))
    }

    /// The commits that `names` name, in their order and each once. A name can also be a range, of at most `limit`
    /// commits.
    pub fn all(&mut self, names: &[&str], limit: usize) -> Result<Vec<Commit>, String> {
        let mut found = Vec::new();
        for name in names {
            match self.find(name)? {
                Some(one) => found.push(one),
                None if name.contains("..") => {
                    let range = self.range(name, &[], limit)?;
                    found.extend(range.map_err(|count| {
                        format!(
                            "'{}' has {} commits, and at most {} are shown at once. Name a shorter range.",
                            repeated(name),
                            digits(count),
                            digits(limit as u64)
                        )
                    })?);
                }
                None => return Err(no_commit(name)),
            }
        }
        let mut seen = BTreeSet::new();
        found.retain(|commit| seen.insert(commit.id.clone()));
        Ok(found)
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
        if self.can_fetch && !paths.is_empty() {
            return Err(format!(
                "the commits that change a path cannot be looked for here: this is a partial clone, and Git {} would fetch what it lacks. Install Git {NEVER_FETCHES} or later, or leave out --path.",
                self.layout.git_version
            ));
        }
        let mut names = Vec::new();
        for path in paths {
            names.push(self.pathspec(path)?);
        }
        let refused = || {
            let paths = match names.is_empty() {
                true => "",
                false => ", and that each path is inside this repository",
            };
            format!(
                "Git cannot list the commits of '{}'. Check with 'git log' that it names commits{paths}.",
                repeated(range)
            )
        };
        let most = format!("--max-count={}", limit.saturating_add(1));
        let commits = self.described(&most, range, &names)?.ok_or_else(refused)?;
        if !self.is_of_commits(range, commits.is_empty())? {
            return Err(no_commit(range));
        }
        if commits.len() <= limit {
            return Ok(Ok(commits));
        }
        let count = self
            .rev_list(&["--count"], range, &names)?
            .ok_or_else(refused)?;
        let count = count.trim_end().parse();
        let count = count.map_err(|_| not_understood("rev-list"))?;
        Ok(Err(count))
    }

    /// Whether everything that a range names is a commit or leads to one. `rev-list` takes the name of a file or a directory
    /// too: it lists nothing for it, and the whole history for a range that excludes it. `is_empty` says that it listed
    /// nothing, as it does for a range without a name, such as the parents of the first commit.
    fn is_of_commits(&mut self, range: &str, is_empty: bool) -> Result<bool, String> {
        let args = ["--revs-only", "--end-of-options", range];
        let printed = self.answer("rev-parse", &args, b"")?;
        let ends = printed.split_terminator('\n');
        let ends = ends.map(|end| CommitId::new(end.strip_prefix('^').unwrap_or(end)));
        let ends: Option<Vec<CommitId>> = ends.collect();
        let ends = ends.filter(|ends| is_empty || !ends.is_empty());
        let ends = ends.ok_or_else(|| not_understood("rev-parse"))?;
        let names = ends.iter().map(|id| format!("{}^{{commit}}", id.as_str()));
        let kinds = self.kinds(&names.collect::<Vec<_>>())?;
        Ok(kinds.iter().all(Option::is_some))
    }

    /// The kind of each of these objects, or none for one that is not here or does not lead to what its name asks for.
    fn kinds(&mut self, names: &[String]) -> Result<Vec<Option<String>>, String> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let asked: String = names.iter().map(|name| format!("{name}\n")).collect();
        let printed = self.answer("cat-file", &["--batch-check"], asked.as_bytes())?;
        let mut lines = printed.split_terminator('\n');
        // `<name> missing`, or `<id> <kind> <size>`.
        let kind = |name: &String| {
            let line = lines.next()?;
            if line.strip_suffix(" missing") == Some(name) {
                return Some(None);
            }
            let mut words = line.split(' ');
            let (id, kind, size) = (words.next()?, words.next()?, words.next()?);
            let is_right = CommitId::new(id).is_some() && size.parse::<u64>().is_ok();
            (is_right && words.next().is_none()).then(|| Some(kind.to_string()))
        };
        let found: Option<Vec<Option<String>>> = names.iter().map(kind).collect();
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

    /// The commits that `rev-list` gives, with their subject lines, or none when it does not take the names.
    fn described(
        &mut self,
        option: &str,
        range: &str,
        paths: &[String],
    ) -> Result<Option<Vec<Commit>>, String> {
        let format = "--format=%H%x00%s";
        let options = [option, "--no-commit-header", "--encoding=UTF-8", format];
        let Some(printed) = self.rev_list(&options, range, paths)? else {
            return Ok(None);
        };
        let one = |line: &str| {
            let (id, subject) = line.split_once('\0')?;
            let subject = subject.to_string();
            Some(Commit {
                id: CommitId::new(id)?,
                known: Known::Here { subject },
            })
        };
        // A subject has no line feed, and it can have what other programs take for the end of a line.
        let commits: Option<Vec<Commit>> = printed.split_terminator('\n').map(one).collect();
        let commits = commits.map(Some);
        commits.ok_or_else(|| not_understood("rev-list"))
    }

    fn rev_list(
        &mut self,
        options: &[&str],
        range: &str,
        paths: &[String],
    ) -> Result<Option<String>, String> {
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
    fn find(&mut self, name: &str) -> Result<Option<Commit>, String> {
        let is_whole = match self.layout.object_format {
            ObjectFormat::Sha1 => name.len() == 40,
            ObjectFormat::Sha256 => name.len() == 64,
        };
        let whole = CommitId::new(&name.to_ascii_lowercase()).filter(|_| is_whole);
        if let Some(id) = whole {
            if self.can_fetch {
                let known = Known::NotAsked;
                return Ok(Some(Commit { id, known }));
            }
            if self.kinds(&[id.as_str().to_string()])? == [None] {
                let known = Known::Absent;
                return Ok(Some(Commit { id, known }));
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
            name = printed.trim_end().to_string();
        }
        let found = self.described("--no-walk", &name, &[])?;
        let mut found = found.unwrap_or_default().into_iter();
        // A name with `^` before it stands for no commit.
        Ok(found.next().filter(|_| found.len() == 0))
    }

    /// What a command printed that has to succeed. Whatever one that failed printed is no answer.
    fn answer(
        &mut self,
        operation: &'static str,
        args: &[&str],
        stdin: &[u8],
    ) -> Result<String, String> {
        match self.ask(&[&[operation], args].concat(), stdin)? {
            (0, printed) => Ok(printed),
            (status, _) => Err(self.failed(operation, status)),
        }
    }

    fn failed(&self, operation: &'static str, status: i32) -> String {
        advice::of_host(&HostError::GitFailed { operation, status }, self.program)
    }

    /// The exit status of a command and what it printed.
    fn ask(&mut self, args: &[&str], stdin: &[u8]) -> Result<(i32, String), String> {
        let output = self.machine.git(Repo::Code, args, stdin);
        let output = output.map_err(|error| advice::of_host(&error, self.program))?;
        // Only a subject line can be something else than UTF-8.
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok((output.status, printed))
    }
}

fn no_commit(name: &str) -> String {
    format!(
        "'{}' names no commit of this repository. Look for it with 'git log --all --oneline'.",
        repeated(name)
    )
}

fn not_understood(operation: &str) -> String {
    format!(
        "'git {operation}' gave an answer that gitregister does not understand. Check that 'git version' is a released version."
    )
}
