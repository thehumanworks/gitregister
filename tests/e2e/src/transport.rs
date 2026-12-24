//! Plain Git as ARCHITECTURE §5.5 "Transport" and §7.1 call it, for the tests that state what Git does there. Nothing of
//! gitregister runs: the store is made by hand, and the register's objects are made in it with plumbing.

use std::path::{Path, PathBuf};

pub use crate::store::{LEDGER, LEDGER_FORMAT};
use crate::{Format, Repo, Run, Sandbox, Started, text};

/// The variable that names a second `git` program. Every test then runs with that one too.
pub const OLD_GIT: &str = "GITREGISTER_TEST_OLD_GIT";

/// Runs `test` with the Git on `PATH`, and once more with the one that [`OLD_GIT`] names.
pub fn with_each_git(test: impl Fn(Option<&Path>)) {
    eprintln!("-- with the git on PATH");
    test(None);
    if let Some(old) = std::env::var_os(OLD_GIT) {
        let old = PathBuf::from(old);
        assert!(
            old.is_absolute() && old.is_file(),
            "{OLD_GIT} is not the absolute path of a program: {}",
            old.display()
        );
        eprintln!("-- with {}", old.display());
        test(Some(&old));
    }
}

/// Two clones of one bare remote, each with a store beside its Git directory.
pub struct Field {
    pub sandbox: Sandbox,
    pub format: Format,
    pub remote: Repo,
    pub a: Repo,
    pub b: Repo,
}

impl Field {
    pub fn new(git: Option<&Path>, format: Format) -> Field {
        let sandbox = Sandbox::plain(git);
        let seed = sandbox.repo_with("seed", format);
        seed.git(&["tag", "light"]);
        seed.git(&["tag", "-a", "-m", "One", "v1"]);
        let remote = sandbox.bare("remote.git", format);
        seed.git(&["push", "-q", text(&remote.dir), "main", "light", "v1"]);
        let a = sandbox.clone_of(&remote, "a", &[]);
        let b = sandbox.clone_of(&remote, "b", &[]);
        let field = Field {
            sandbox,
            format,
            remote,
            a,
            b,
        };
        field.add_store(&field.a);
        field.add_store(&field.b);
        field
    }

    /// Makes the store of a repository, with no setting but the object format, and an empty directory for
    /// `core.hooksPath` beside it.
    pub fn add_store(&self, repo: &Repo) {
        let register = repo.register_dir();
        std::fs::create_dir_all(register.join("no-hooks")).expect("a directory");
        let store = register.join("store.git");
        repo.git(&[
            "init",
            "-q",
            "--bare",
            self.format.option(),
            "--template=",
            text(&store),
        ]);
    }

    /// A clone of the remote with options of `git clone`, and its store.
    pub fn clone_with(&self, name: &str, options: &[&str]) -> Repo {
        let repo = self.sandbox.clone_of(&self.remote, name, options);
        self.add_store(&repo);
        repo
    }

    /// One more bare repository, with the branch and the tags of the remote.
    pub fn second_remote(&self, name: &str) -> Repo {
        self.sandbox
            .clone_of(&self.remote, name, &["--bare", "--single-branch"])
    }

    /// The object name of nothing.
    pub fn zero(&self) -> String {
        "0".repeat(self.remote.head().len())
    }
}

/// The URL of a repository on this machine that makes Git use its transport.
pub fn url(path: &Path) -> String {
    format!("file://{}", text(path))
}

/// Makes a commit in the store of `repo`, with two small files and no ref. `note` makes it unlike every other.
#[track_caller]
pub fn register_commit(repo: &Repo, note: &str, parents: &[&str]) -> String {
    let store = repo.store();
    let write = |args: &[&str], input: &str| {
        let run = store.git_run(args, input.as_bytes());
        run.ok();
        run.out().trim_end().to_string()
    };
    let hash = ["hash-object", "-w", "--stdin"];
    let format = write(&hash, LEDGER_FORMAT);
    let blob = write(&hash, note);
    let tree = write(
        &["mktree"],
        &format!("100644 blob {format}\tformat\n100644 blob {blob}\tnote\n"),
    );
    let mut args = vec!["commit-tree", "-m", "register", &tree];
    for parent in parents {
        args.extend_from_slice(&["-p", parent]);
    }
    write(&args, "")
}

/// The value of a ref of `repo`, or none.
#[track_caller]
pub fn value(repo: &Repo, name: &str) -> Option<String> {
    let run = repo.git_run(&["rev-parse", "--verify", "--quiet", name]);
    (run.status == Some(0)).then(|| run.out().trim_end().to_string())
}

/// Whether the store of `repo` holds the object itself, not through another repository.
#[track_caller]
pub fn store_has(repo: &Repo, object: &str) -> bool {
    repo.store()
        .git_run(&["cat-file", "-e", object], b"")
        .status
        == Some(0)
}

/// Whether `repo` itself holds the object. It never asks a remote for it.
#[track_caller]
pub fn code_has(repo: &Repo, object: &str) -> bool {
    // Not `cat-file -e`: in a partial clone that would fetch the object.
    let all = repo.git(&[
        "cat-file",
        "--batch-all-objects",
        "--batch-check=%(objectname)",
    ]);
    all.lines().any(|line| line == object)
}

/// A transport command of ARCHITECTURE §5.5 on a code repository.
pub struct Call<'a> {
    repo: &'a Repo,
    args: Vec<String>,
    config: Vec<String>,
    variables: Vec<(String, String)>,
}

impl<'a> Call<'a> {
    fn new(repo: &'a Repo, args: &[&str]) -> Call<'a> {
        let hooks = format!(
            "core.hooksPath={}",
            text(&repo.register_dir().join("no-hooks"))
        );
        let call = Call {
            repo,
            args: args.iter().map(|arg| arg.to_string()).collect(),
            config: Vec::new(),
            variables: Vec::new(),
        };
        call.config(&hooks)
            .config("maintenance.auto=false")
            .config("gc.auto=0")
            .variable("GIT_NO_REPLACE_OBJECTS", "1")
            .variable("GIT_TERMINAL_PROMPT", "0")
    }

    /// `git ls-remote`.
    pub fn look(repo: &'a Repo) -> Call<'a> {
        Call::new(repo, &["ls-remote"])
    }

    /// `git fetch` with its objects going to the store.
    pub fn fetch(repo: &'a Repo) -> Call<'a> {
        let options = [
            "fetch",
            "--no-write-fetch-head",
            "--no-tags",
            "--no-recurse-submodules",
            "--refmap=",
        ];
        let store = repo.store().path.join("objects");
        let code = repo.common_dir().join("objects");
        Call::new(repo, &options)
            .variable("GIT_OBJECT_DIRECTORY", text(&store))
            .variable("GIT_ALTERNATE_OBJECT_DIRECTORIES", text(&code))
    }

    /// `git push` with the store's objects within reach.
    pub fn push(repo: &'a Repo) -> Call<'a> {
        let store = repo.store().path.join("objects");
        Call::new(repo, &["push", "--porcelain"])
            .variable("GIT_ALTERNATE_OBJECT_DIRECTORIES", text(&store))
    }

    /// One more setting for this command (`git -c`).
    pub fn config(mut self, setting: &str) -> Call<'a> {
        self.config.push(setting.to_string());
        self
    }

    /// One more environment variable for this command.
    pub fn variable(mut self, name: &str, value: &str) -> Call<'a> {
        self.variables.push((name.to_string(), value.to_string()));
        self
    }

    pub fn start(self, args: &[&str]) -> Started {
        let mut command = self.repo.env.command("git", &self.repo.dir);
        command.arg(format!("--git-dir={}", text(&self.repo.git_dir())));
        for setting in &self.config {
            command.args(["-c", setting]);
        }
        command.args(&self.args).args(args);
        command.envs(self.variables);
        Started::new(command, b"")
    }

    #[track_caller]
    pub fn run(self, args: &[&str]) -> Run {
        self.start(args).wait()
    }
}

/// Pushes one register commit to `name` with a lease: the value that the remote's ref must have, empty for none. An empty
/// `commit` deletes the ref.
#[track_caller]
pub fn push_leased(repo: &Repo, commit: &str, name: &str, expected: &str) -> Run {
    let lease = format!("--force-with-lease={name}:{expected}");
    Call::push(repo).run(&[&lease, "origin", &format!("{commit}:{name}")])
}

/// One line of `git push --porcelain` about a ref.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefLine {
    /// ` ` fast-forward, `+` forced, `-` deleted, `*` new, `!` refused, `=` up to date.
    pub flag: char,
    /// `<from>:<to>` as Git prints it.
    pub refs: String,
    /// The summary, without the reason.
    pub summary: String,
    /// The reason in parentheses, or nothing.
    pub reason: String,
}

/// What `git push --porcelain` printed about one URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pushed {
    pub url: String,
    pub refs: Vec<RefLine>,
    /// Git printed `Done`.
    pub done: bool,
}

/// Reads the output of `git push --porcelain`. Every line must have a known shape.
#[track_caller]
pub fn pushed(run: &Run) -> Vec<Pushed> {
    let mut all: Vec<Pushed> = Vec::new();
    for line in run.out().lines() {
        if let Some(url) = line.strip_prefix("To ") {
            all.push(Pushed {
                url: url.to_string(),
                refs: Vec::new(),
                done: false,
            });
            continue;
        }
        let last = all
            .last_mut()
            .unwrap_or_else(|| panic!("a line before any URL: {line:?}\n{}", run.describe()));
        if line == "Done" {
            last.done = true;
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let [flag, refs, rest] = parts[..] else {
            panic!("a line of another shape: {line:?}\n{}", run.describe());
        };
        let (summary, reason) = match rest.split_once(" (") {
            Some((summary, reason)) => (summary, reason.trim_end_matches(')')),
            None => (rest, ""),
        };
        assert_eq!(flag.len(), 1, "a flag is one character\n{}", run.describe());
        last.refs.push(RefLine {
            flag: flag.chars().next().expect("one character"),
            refs: refs.to_string(),
            summary: summary.to_string(),
            reason: reason.to_string(),
        });
    }
    all
}

/// The one line about the one ref that was pushed to one URL.
#[track_caller]
pub fn pushed_one(run: &Run) -> RefLine {
    let all = pushed(run);
    match &all[..] {
        [Pushed { refs, .. }] if refs.len() == 1 => refs[0].clone(),
        _ => panic!("not one line about one ref\n{}", run.describe()),
    }
}

/// Checks that a push was refused with status 1 and gives back the summary and the reason, as in
/// `[rejected] (stale info)`.
#[track_caller]
pub fn refusal(run: &Run) -> String {
    run.status(1);
    let line = pushed_one(run);
    assert_eq!(line.flag, '!', "{}", run.describe());
    format!("{} ({})", line.summary, line.reason)
}

/// Writes a shell script that can be run.
pub fn script(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    std::fs::write(path, format!("#!/bin/sh\n{body}")).expect("a script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    }
}

/// Puts hooks into `hooks` that each add to `log`: a line with the hook's name and its arguments, then what it reads on
/// standard input.
pub fn logging_hooks(hooks: &Path, names: &[&str], log: &Path) {
    let log = text(log);
    for name in names {
        script(
            &hooks.join(name),
            &format!("{{ echo \"{name} $*\"; cat; }} >> '{log}'\n"),
        );
    }
}

/// What the hooks have written, which is then forgotten. Nothing when none ran.
pub fn take_log(log: &Path) -> String {
    let content = std::fs::read_to_string(log).unwrap_or_default();
    if log.exists() {
        std::fs::remove_file(log).expect("the log can be removed");
    }
    content
}
