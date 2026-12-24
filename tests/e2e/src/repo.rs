//! A code repository of a test.

use std::path::{Path, PathBuf};

use crate::{Env, Picture, Run, Started, Store, eventually};

/// The date of the first commit in every repository: 2025-12-22. Each later commit is a minute later.
pub const FIRST_COMMIT: u64 = 1_766_430_000;

/// How a repository names its objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Sha1,
    Sha256,
}

impl Format {
    pub(crate) fn option(self) -> &'static str {
        match self {
            Format::Sha1 => "--object-format=sha1",
            Format::Sha256 => "--object-format=sha256",
        }
    }

    /// The name as Git and `status` print it.
    pub fn name(self) -> &'static str {
        match self {
            Format::Sha1 => "sha1",
            Format::Sha256 => "sha256",
        }
    }
}

/// A repository, seen from the directory that commands run in.
#[derive(Clone, Debug)]
pub struct Repo {
    pub env: Env,
    pub dir: PathBuf,
}

impl Repo {
    pub(crate) fn at(env: &Env, dir: PathBuf) -> Repo {
        Repo {
            env: env.clone(),
            dir,
        }
    }

    /// The same repository, seen from a directory inside it.
    pub fn from_dir(&self, name: &str) -> Repo {
        Repo::at(&self.env, self.dir.join(name))
    }

    /// Runs `gitregister` here.
    #[track_caller]
    pub fn register(&self, args: &[&str]) -> Run {
        self.env.register(&self.dir, args)
    }

    /// Runs `git register` here.
    #[track_caller]
    pub fn git_register(&self, args: &[&str]) -> Run {
        self.env.git_register(&self.dir, args)
    }

    /// Runs `gitregister` here and checks that the code repository is the same afterwards (REQ-STORE-004). `init` may add
    /// the four hook files that it is asked for (REQ-INST-001), and change none.
    #[track_caller]
    pub fn register_watched(&self, args: &[&str]) -> Run {
        let before = self.picture();
        let run = self.register(args);
        let mut lines = before.differences(&self.picture());
        if args == ["init"] {
            let hooks = [
                "prepare-commit-msg",
                "post-commit",
                "post-rewrite",
                "pre-push",
            ];
            let hooks = hooks.map(|hook| format!("new:     git hooks/{hook} ("));
            lines.retain(|line| !hooks.iter().any(|hook| line.starts_with(hook)));
        }
        assert!(
            lines.is_empty(),
            "the code repository changed:\n{}\n{}",
            lines.join("\n"),
            run.describe()
        );
        run
    }

    /// Starts `gitregister` here and does not wait for it.
    pub fn start(&self, args: &[&str]) -> Started {
        Started::new(self.env.register_command(&self.dir, args), b"")
    }

    /// Waits for writers that were started together, each given with its arguments. Each must succeed.
    ///
    /// A writer waits for the lock for a bounded time only (ARCHITECTURE §5.1), so on a slow machine the last of many
    /// may be refused because the others are still at work. That is no failure as long as it is said, so such a
    /// writer is run again, and must then succeed. It is known by its message, which has to be the one that the same
    /// command gives while the test holds the lock; every other refusal fails the test.
    #[track_caller]
    pub fn finish_all(&self, started: Vec<(Started, Vec<String>)>) {
        let runs: Vec<(Run, Vec<String>)> = started
            .into_iter()
            .map(|(program, args)| (program.wait(), args))
            .collect();
        for (run, args) in runs {
            if run.status == Some(0) {
                continue;
            }
            run.refused(2);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let lock = std::fs::File::options()
                .write(true)
                .open(self.register_dir().join("lock"))
                .unwrap_or_else(|_| {
                    panic!("a writer failed, and there is no lock\n{}", run.describe())
                });
            lock.lock().expect("the lock is free");
            let busy = self.register(&args);
            drop(lock);
            // Status 0: another writer has stored the same thing meanwhile, so there is nothing to wait for.
            if busy.status != Some(0) {
                assert_eq!(
                    run.err(),
                    busy.err(),
                    "a writer failed, and not because the lock was busy\n{}",
                    run.describe()
                );
            }
            self.register(&args).ok();
        }
    }

    /// How many sessions `status --json` says are recorded. The specification doesn't name the member; this is the
    /// one place that knows it.
    #[track_caller]
    pub fn recorded_sessions(&self) -> u64 {
        self.register(&["status", "--json"])
            .ok()
            .json()
            .at("recorded.sessions")
            .number()
    }

    /// Runs Git here and returns its standard output without the last line end. Git must succeed.
    #[track_caller]
    pub fn git(&self, args: &[&str]) -> String {
        let run = self.git_run(args);
        assert_eq!(run.status, Some(0), "Git failed\n{}", run.describe());
        run.out().trim_end_matches('\n').to_string()
    }

    /// Runs Git here, whatever its status is.
    #[track_caller]
    pub fn git_run(&self, args: &[&str]) -> Run {
        self.env.git_at(&self.dir, FIRST_COMMIT, args, b"")
    }

    /// Writes a file of the working tree.
    pub fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(&path, text).expect("a file can be written");
        path
    }

    /// Commits everything in the working tree and returns the commit's ID.
    #[track_caller]
    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        let earlier: u64 = self
            .git(&["rev-list", "--count", "--all"])
            .parse()
            .expect("a number");
        self.env
            .git_at(
                &self.dir,
                FIRST_COMMIT + 60 * earlier,
                &["commit", "-q", "--allow-empty", "-m", message],
                b"",
            )
            .ok();
        self.head()
    }

    /// The ID of the commit that is checked out.
    #[track_caller]
    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    /// The Git directory of this worktree.
    pub fn git_dir(&self) -> PathBuf {
        PathBuf::from(self.git(&["rev-parse", "--absolute-git-dir"]))
    }

    /// The Git directory that all worktrees share.
    pub fn common_dir(&self) -> PathBuf {
        PathBuf::from(self.git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]))
    }

    /// Where the specification puts everything of gitregister: `<git common dir>/register`.
    pub fn register_dir(&self) -> PathBuf {
        self.common_dir().join("register")
    }

    /// The store, whether it exists or not.
    pub fn store(&self) -> Store {
        Store::new(&self.env, self.register_dir())
    }

    /// Leaves work of every kind lying around: a stash, a staged change, a change that is not staged, an untracked
    /// file and an ignored one.
    pub fn make_messy(&self) {
        self.write("readme.txt", "stashed\n");
        self.git(&["stash", "push", "-q"]);
        self.write("src/main.txt", "staged\n");
        self.git(&["add", "src/main.txt"]);
        self.write("readme.txt", "changed and not staged\n");
        self.write("untracked file.txt", "untracked\n");
        self.write(".gitignore", "ignored\n");
        self.write("ignored", "ignored\n");
    }

    /// A picture of everything in the repository but the register's own directory.
    pub fn picture(&self) -> Picture {
        // A commit of the test starts Git's own maintenance in the background, which holds this file while it looks
        // whether there is work. The picture is taken when it is done.
        let maintenance = self.common_dir().join("objects/maintenance.lock");
        eventually(
            "Git's maintenance ended",
            || (!maintenance.exists()).then_some(()),
            || maintenance.display().to_string(),
        );
        let is_bare = self.git(&["rev-parse", "--is-bare-repository"]) == "true";
        let mut roots: Vec<(&str, PathBuf)> = vec![("git", self.common_dir())];
        if !is_bare {
            let top = self.git(&["rev-parse", "--show-toplevel"]);
            roots.push(("tree", PathBuf::from(top)));
        }
        Picture::take(
            &roots,
            &self.refs(),
            &self.git(&["config", "--local", "--list"]),
        )
    }

    /// Every ref with its value, one per line, `HEAD` included.
    pub fn refs(&self) -> String {
        let head = std::fs::read_to_string(self.git_dir().join("HEAD")).expect("HEAD");
        let refs = self.git(&["for-each-ref", "--format=%(refname) %(objectname)"]);
        format!("HEAD {}\n{refs}", head.trim_end())
    }
}

/// True when `path` is `dir` or lies in it.
pub(crate) fn is_in(path: &Path, dir: &Path) -> bool {
    path.starts_with(dir)
}
