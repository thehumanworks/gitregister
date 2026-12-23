//! Commits of the user's repository: how a person names them, and what Git says about them. Everything here only reads, and
//! none of it makes Git fetch (ARCHITECTURE section 7.3).

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_host::{GitVersion, Host, Layout, ObjectFormat, Repo};

use crate::advice;
use crate::words::{digits, repeated};

/// The oldest Git that knows `GIT_NO_LAZY_FETCH`, which the host sets.
const NEVER_FETCHES: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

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
        let mut code = Code {
            machine,
            layout,
            program,
            can_fetch: false,
        };
        // Only a partial clone has commits that Git would fetch, and only an older Git would do it.
        if layout.git_version < NEVER_FETCHES {
            let keys = r"^(extensions\.partialclone|remote\..*\.(promisor|partialclonefilter))$";
            let (status, _) = code.ask(&["config", "--get-regexp", keys], b"")?;
            code.can_fetch = status == 0;
        }
        Ok(code)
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
        if commits.is_empty() && !self.is_of_commits(range)? {
            return Err(no_commit(range));
        }
        if commits.len() <= limit {
            return Ok(Ok(commits));
        }
        let count = self
            .rev_list(&["--count"], range, &names)?
            .ok_or_else(refused)?;
        let count = count.trim_end().parse().map_err(|_| not_understood())?;
        Ok(Err(count))
    }

    /// Whether everything that a range names is a commit or leads to one. For the name of a file or a directory `rev-list`
    /// lists nothing and is content.
    fn is_of_commits(&mut self, range: &str) -> Result<bool, String> {
        let args = ["rev-parse", "--revs-only", "--end-of-options", range];
        let (_, printed) = self.ask(&args, b"")?;
        let ends = printed.lines().map(|id| id.trim_start_matches('^'));
        let ends = ends.filter_map(CommitId::new);
        let asked: String = ends
            .map(|id| format!("{}^{{commit}}\n", id.as_str()))
            .collect();
        let (_, printed) = self.ask(&["cat-file", "--batch-check"], asked.as_bytes())?;
        Ok(!printed.lines().any(|line| line.ends_with(" missing")))
    }

    /// Whether the repository lacks the older commits, so that a range can end before its end.
    pub fn is_shallow(&mut self) -> Result<bool, String> {
        let (_, printed) = self.ask(&["rev-parse", "--is-shallow-repository"], b"")?;
        Ok(printed == "true\n")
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
        commits.map(Some).ok_or_else(not_understood)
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
            let asked = format!("{}\n", id.as_str());
            let (_, printed) = self.ask(&["cat-file", "--batch-check"], asked.as_bytes())?;
            if printed.ends_with(" missing\n") {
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

fn not_understood() -> String {
    "'git rev-list' gave an answer that gitregister does not understand. Check that 'git version' is a released version."
        .to_string()
}
