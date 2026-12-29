//! What the tests of `git register scan` share: sessions and commits of the past, which no hook told of, and what a scan
//! says about them (ARCHITECTURE §5.10, FORMATS §8).
//!
//! The past is fixed (January 2026), so a test gives the same records on every day. `init` runs at the time of the clock,
//! so all of the past lies before the bound that it writes.

use std::path::Path;

use crate::transport::with_each_git;
use crate::{Agent, Json, NO_HOOKS, Program, Repo, Sandbox, text};

/// 2026-01-10 00:00:00 UTC: the day on which the past of a test begins.
pub const DAY: u64 = 1_768_003_200;
pub const HOUR: u64 = 3600;
pub const DAYS: u64 = 86_400;

/// A sandbox with the directories of both agents, whose Git is `git` when one is given.
pub fn sandbox(git: Option<&Path>) -> Sandbox {
    let sandbox = Sandbox::plain(git);
    for dir in [".claude", ".codex"] {
        std::fs::create_dir_all(sandbox.env.home().join(dir)).expect("a directory");
    }
    sandbox
}

/// Runs `test` in a sandbox with each Git of the suite.
pub fn in_each_sandbox(test: impl Fn(&Sandbox)) {
    with_each_git(|git| test(&sandbox(git)));
}

/// A session of the past that began at `start`, edited `file` in `repo`, committed it and ended 30 seconds later. Its file
/// was last changed then, and no hook told of anything.
#[track_caller]
pub fn past_work(
    sandbox: &Sandbox,
    program: Program,
    repo: &Repo,
    n: u32,
    start: u64,
    file: &str,
) -> (Agent, String) {
    let mut agent = Agent::past(sandbox, program, &repo.dir, n, start);
    agent.prompt(&format!("Please write {file}"));
    agent.at(start + 10);
    agent.edit(&repo.dir.join(file), &format!("written by session {n}\n"));
    repo.git(&["add", "--", file]);
    agent.at(start + 20);
    agent.git_unseen(repo, &["commit", "-m", &format!("Add {file}")]);
    let commit = repo.head();
    agent.at(start + 30);
    agent.response("Done.");
    agent.set_modified(start + 30);
    (agent, commit)
}

/// The session goes on at `seconds`: it edits `file` in `repo` once more and leaves it for a person to commit.
pub fn leave_edit(agent: &mut Agent, repo: &Repo, seconds: u64, file: &str) {
    agent.at(seconds);
    agent.edit(&repo.dir.join(file), &format!("left at {seconds}\n"));
    agent.set_modified(seconds);
}

/// The numbers of a scan that found nothing: what a test expects is this with a few of them changed.
pub fn numbers(changed: &[(&str, u64)]) -> Vec<(String, u64)> {
    let names = [
        "files.refused.tooLarge",
        "files.refused.excluded",
        "files.refused.compressed",
        "files.refused.unreadable",
        "files.refused.newer",
        "sessions.captured",
        "sessions.grown",
        "sessions.unchanged",
        "sessions.elsewhere",
        "sessions.purged",
        "sessions.before",
        "commits.looked",
        "commits.unreachable",
        "commits.rewritten",
        "links",
    ];
    for (name, _) in changed {
        assert!(names.contains(name), "{name} is no number of a scan");
    }
    let value = |name: &str| {
        changed
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |(_, v)| *v)
    };
    names.map(|name| (name.to_string(), value(name))).to_vec()
}

/// Checks the numbers of a scan's document: those that are named, and 0 for every other.
#[track_caller]
pub fn assert_numbers(document: &Json, changed: &[(&str, u64)]) {
    let expected = numbers(changed);
    let is: Vec<(String, u64)> = expected
        .iter()
        .map(|(name, _)| (name.clone(), document.at(name).number()))
        .collect();
    assert!(
        is == expected,
        "the numbers of the scan\nprinted:   {is:?}\nspecified: {expected:?}\n{document:?}"
    );
}

impl Repo {
    /// Runs `scan --json` with more arguments. It must end with status 0.
    #[track_caller]
    pub fn scan(&self, args: &[&str]) -> Json {
        let mut all = vec!["scan", "--json"];
        all.extend_from_slice(args);
        self.register(&all).ok().json()
    }

    /// A person stages the named files and commits them at `seconds`, and no hook runs. Returns the commit's ID.
    #[track_caller]
    pub fn commit_at(&self, seconds: u64, files: &[&str], message: &str) -> String {
        let mut add = vec!["add", "--"];
        add.extend_from_slice(files);
        self.git(&add);
        self.git_dated(seconds, &["commit", "-q", "-m", message]);
        self.head()
    }

    /// Runs Git here with `seconds` as the date of any commit that it makes, and without hooks. Git must succeed.
    #[track_caller]
    pub fn git_dated(&self, seconds: u64, args: &[&str]) {
        let args = [&NO_HOOKS, args].concat();
        self.env.git_at(&self.dir, seconds, &args, b"").ok();
    }

    /// The link records of the ledger about one commit: `<session> <kind> <evidence>…`, sorted. `show` makes one line of
    /// two observations of a link, so what stands in the ledger twice is only seen here.
    #[track_caller]
    pub fn link_records(&self, commit: &str) -> Vec<String> {
        let mut lines: Vec<String> = self
            .store()
            .records("links")
            .iter()
            .filter(|(_, link)| link.at("commit").text() == commit)
            .map(|(_, link)| {
                let mut line = format!("{} {}", link.at("session").text(), link.at("kind").text());
                for tag in link.at("evidence").items() {
                    line.push(' ');
                    line.push_str(tag.text());
                }
                line
            })
            .collect();
        lines.sort();
        lines
    }
}

/// Checks that no text of `needles` is in the store, in any other file of the register or in a file's name there.
#[track_caller]
pub fn assert_nowhere(repo: &Repo, needles: &[&str]) {
    for needle in needles {
        let places = repo.store().find(needle);
        assert!(places.is_empty(), "{needle:?} is in {places:?}");
    }
}

/// Packs a file as Codex does with one that is a week old: `<name>.zst` takes its place, with its time.
#[track_caller]
pub fn pack(sandbox: &Sandbox, file: &Path) {
    let packed = format!("{}.zst", text(file));
    let mut zstd = sandbox
        .env
        .command("zstd", file.parent().expect("a parent"));
    zstd.args(["-q", "--rm", "-o", &packed, text(file)]);
    let status = zstd.status().expect("zstd is in the dev shell");
    assert!(status.success(), "zstd failed for {}", file.display());
}
