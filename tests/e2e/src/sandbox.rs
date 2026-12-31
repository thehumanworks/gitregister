//! A directory of its own for each test, and an environment that nothing of the machine leaks into.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use crate::repo::FIRST_COMMIT;
use crate::{Format, Repo, Run, Started};

/// The author and committer of every commit that the harness makes.
pub const AUTHOR: (&str, &str) = ("Ada Example", "ada@example.com");

static COUNT: AtomicU32 = AtomicU32::new(0);

/// Where the sandboxes are. Without symbolic links (macOS: /tmp), so that paths compare equal to the ones that Git prints.
fn temporary() -> PathBuf {
    std::env::temp_dir()
        .canonicalize()
        .expect("a temporary directory")
}

/// The variable that every process of a test gets. The temporary directory can lie in a repository, as a directory in the
/// repository of this project does, and Git looks for one in the directories above. With this it does not go up into the
/// temporary directory, so a place without a repository is one. The sandbox itself would not do: Git does not heed the
/// name of the directory that it starts in, and tests work there too.
pub fn ceiling() -> (&'static str, PathBuf) {
    ("GIT_CEILING_DIRECTORIES", temporary())
}

/// How the programs of one test run: their home, their `PATH` and nothing else of the caller.
#[derive(Clone, Debug)]
pub struct Env {
    root: PathBuf,
    transport: Arc<OnceLock<LocalTransport>>,
}

/// Only transport fixtures that install their own server may use these protocols.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LocalTransport {
    Ssh,
    Login,
}

impl Env {
    /// The scene may already have cloned this environment into several repositories.
    pub(crate) fn installed(&self, transport: LocalTransport) {
        assert_eq!(*self.transport.get_or_init(|| transport), transport);
    }

    fn protocols(&self) -> &'static str {
        let (helper, protocols) = match self.transport.get() {
            Some(LocalTransport::Ssh) => ("ssh", "file:ssh"),
            Some(LocalTransport::Login) => ("git-remote-login", "file:login"),
            None => return "file",
        };
        // Never fall through to the caller's program if the fixture is missing.
        #[cfg(unix)]
        if let Ok(file) = self.bin().join(helper).symlink_metadata() {
            use std::os::unix::fs::PermissionsExt;
            if file.is_file() && file.permissions().mode() & 0o100 != 0 {
                return protocols;
            }
        }
        "file"
    }

    /// `program` in `dir` with an environment that holds only what is set here.
    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>, dir: &Path) -> Command {
        let mut command = Command::new(program);
        // Nothing of the caller but PATH: no GIT_* variable (a hook of this repository may be running the
        // tests), no XDG_CONFIG_HOME, no agent's marker.
        command
            .env_clear()
            .envs([ceiling()])
            .current_dir(dir)
            .env("PATH", self.search_path())
            .env("HOME", self.root.join("home"))
            .env("TMPDIR", self.root.join("tmp"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.root.join("global.config"))
            .env("GIT_CONFIG_SYSTEM", self.root.join("system.config"))
            // Ordinary tests, including ones with real forge names, can use only local files.
            .env("GIT_ALLOW_PROTOCOL", self.protocols());
        command
    }

    /// `gitregister` in `dir` with `args`.
    pub fn register_command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut command = self.command(crate::binary(), dir);
        command.args(args);
        command
    }

    /// Runs `gitregister` in `dir` with more environment variables, for tests about what the caller's environment
    /// may do.
    #[track_caller]
    pub fn register_with(&self, dir: &Path, args: &[&str], variables: &[(&str, &str)]) -> Run {
        let mut command = self.register_command(dir, args);
        command.envs(variables.iter().copied());
        Started::new(command, b"").wait()
    }

    /// Runs `gitregister` in `dir`.
    #[track_caller]
    pub fn register(&self, dir: &Path, args: &[&str]) -> Run {
        Started::new(self.register_command(dir, args), b"").wait()
    }

    /// Runs `git register` in `dir`: Git finds the program under its second name on `PATH`.
    #[track_caller]
    pub fn git_register(&self, dir: &Path, args: &[&str]) -> Run {
        let mut command = self.command("git", dir);
        command.arg("register").args(args);
        Started::new(command, b"").wait()
    }

    /// Runs plain Git in `dir`, with the fixed author and `seconds` as the date of any commit that it makes.
    #[track_caller]
    pub fn git_at(&self, dir: &Path, seconds: u64, args: &[&str], input: &[u8]) -> Run {
        let date = format!("{seconds} +0000");
        let mut command = self.command("git", dir);
        command
            .args(args)
            .env("GIT_AUTHOR_NAME", AUTHOR.0)
            .env("GIT_AUTHOR_EMAIL", AUTHOR.1)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_NAME", AUTHOR.0)
            .env("GIT_COMMITTER_EMAIL", AUTHOR.1)
            .env("GIT_COMMITTER_DATE", &date);
        Started::new(command, input).wait()
    }

    /// The scratch home directory.
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// The directory that holds the link named `git-register`.
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn search_path(&self) -> std::ffi::OsString {
        let caller = std::env::var_os("PATH").expect("the caller has a PATH");
        let parts = std::iter::once(self.bin()).chain(std::env::split_paths(&caller));
        std::env::join_paths(parts).expect("a PATH")
    }
}

/// The directory of one test. It is removed when the test ends, also when it fails, unless `GITREGISTER_E2E_KEEP`
/// is set: then its path is printed.
pub struct Sandbox {
    pub env: Env,
}

impl Sandbox {
    #[allow(clippy::new_without_default)] // allow: a new sandbox writes to the disk, which `default()` would hide
    pub fn new() -> Sandbox {
        Sandbox::with_git(None)
    }

    /// [`Sandbox::new`] in which everything runs the given `git`, gitregister and the other end of a transport included.
    pub fn with_git(git: Option<&Path>) -> Sandbox {
        let sandbox = Sandbox::plain(git);
        #[cfg(unix)]
        std::os::unix::fs::symlink(crate::binary(), sandbox.env.bin().join("git-register"))
            .expect("a link");
        sandbox
    }

    /// A sandbox for tests about plain Git: `gitregister` is not in it and need not be built. With `git`, that program is
    /// the `git` of everything that runs in it, hooks and the other end of a transport included.
    pub fn plain(git: Option<&Path>) -> Sandbox {
        let sandbox = Sandbox::empty();
        if let Some(git) = git {
            // A script and not a link: a Git that finds its other programs from its own path would look beside the link.
            let git = crate::text(git).replace('\'', r"'\''");
            crate::transport::script(
                &sandbox.env.bin().join("git"),
                &format!("exec '{git}' \"$@\"\n"),
            );
        }
        sandbox
    }

    fn empty() -> Sandbox {
        let name = format!(
            "gitregister-e2e-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let root = temporary().join(name);
        // What an earlier process with the same ID left.
        if root.exists() {
            remove(&root);
        }
        for dir in ["home", "tmp", "bin"] {
            std::fs::create_dir_all(root.join(dir)).expect("the sandbox can be made");
        }
        // A git config --global write replaces its target by rename. Never use a shared
        // file there, even an empty device such as /dev/null (M7-5 item 140).
        for file in ["global.config", "system.config"] {
            std::fs::File::create_new(root.join(file)).expect("a private Git configuration");
        }
        Sandbox {
            env: Env {
                root,
                transport: Arc::default(),
            },
        }
    }

    /// A path in the sandbox.
    pub fn path(&self, name: &str) -> PathBuf {
        self.env.root.join(name)
    }

    /// Writes a file in the sandbox, outside every repository, and returns its path.
    pub fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(&path, bytes).expect("a file can be written");
        crate::text(&path).to_string()
    }

    /// A repository with two commits on `main`, whose objects have SHA-1 names.
    pub fn repo(&self, name: &str) -> Repo {
        self.repo_with(name, Format::Sha1)
    }

    /// A repository with two commits on `main` and object names of `format`.
    pub fn repo_with(&self, name: &str, format: Format) -> Repo {
        let repo = self.empty_repo(name, format);
        repo.write("readme.txt", "one\n");
        repo.write("src/main.txt", "fn main\n");
        repo.commit("First commit");
        repo.write("readme.txt", "one\ntwo\n");
        repo.commit("Second commit");
        repo
    }

    /// The repository of [`Sandbox::repo`] after `gitregister init`.
    #[track_caller]
    pub fn registered(&self, name: &str) -> Repo {
        let repo = self.repo(name);
        repo.register(&["init"]).ok();
        repo
    }

    /// A repository with no commit yet.
    pub fn empty_repo(&self, name: &str, format: Format) -> Repo {
        let dir = self.path(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        let repo = Repo::at(&self.env, dir);
        repo.git(&["init", "-q", "-b", "main", format.option(), "."]);
        repo
    }

    /// A bare repository, empty.
    pub fn bare(&self, name: &str, format: Format) -> Repo {
        let dir = self.path(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        let repo = Repo::at(&self.env, dir);
        repo.git(&["init", "-q", "--bare", "-b", "main", format.option(), "."]);
        repo
    }

    /// A clone of `source` over Git's own transport (never by copying files), with more options of `git clone`:
    /// `--bare`, `--depth=1`, `--filter=blob:none`.
    pub fn clone_of(&self, source: &Repo, name: &str, options: &[&str]) -> Repo {
        // The source must allow a clone to leave objects out and to ask for them later.
        source.git(&["config", "uploadpack.allowFilter", "true"]);
        source.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let url = format!("file://{}", crate::text(&source.git_dir()));
        let dir = self.path(name);
        let mut args = vec!["clone", "-q"];
        args.extend_from_slice(options);
        args.extend_from_slice(&[&url, crate::text(&dir)]);
        self.env
            .git_at(&self.env.root, FIRST_COMMIT, &args, b"")
            .ok();
        Repo::at(&self.env, dir)
    }

    /// A linked worktree of `repo` on a new branch.
    pub fn worktree(&self, repo: &Repo, name: &str) -> Repo {
        let dir = self.path(name);
        repo.git(&["worktree", "add", "-q", "-b", name, crate::text(&dir)]);
        Repo::at(&self.env, dir)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if std::env::var_os("GITREGISTER_E2E_KEEP").is_some() {
            eprintln!("kept: {}", self.env.root.display());
            return;
        }
        remove(&self.env.root);
    }
}

/// Removes a directory. A writer that a test killed can have left a Git at work that still adds files, so a
/// failure is tried again for a while. What cannot be removed is left: a test must not fail for that.
fn remove(dir: &Path) {
    let start = std::time::Instant::now();
    while std::fs::remove_dir_all(dir).is_err() && dir.exists() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            eprintln!("could not remove {}", dir.display());
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
