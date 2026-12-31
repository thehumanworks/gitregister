//! `init`, `uninstall` and the checks of `doctor` about hooks, with the built program, real Git and files of agents in a
//! directory of their own. No test here sees the home of the person who runs it.

mod agents;
mod amended;
mod antigravity;
mod asked;
mod by_hand;
mod detached;
mod doctor;
pub mod drained;
pub mod machine;
mod moved;
mod news;
mod passed_by;
mod pi;
mod rewritten;
mod sections;
mod serial;
mod shared;
mod somebody;
pub mod squashed;
mod temporary;
mod ways;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use register_core::event::{Body, EventName, Parsed, parse};

use crate::running::Running;
use crate::support::put_program;
use crate::{Ran, TempDir, everything, git, in_the_end};

/// The hooks, in the order in which they are printed.
pub const HOOKS: [&str; 4] = [
    "prepare-commit-msg",
    "post-commit",
    "post-rewrite",
    "pre-push",
];

/// A home, a program in a directory of its own, a repository, and a bare one beside it as `origin`.
pub struct World {
    pub dir: TempDir,
    /// More variables, which can also replace those of the world.
    pub env: Vec<(String, String)>,
    /// The directory of the Git that everything here runs, when it is not the one of the path.
    git: Option<PathBuf>,
    /// The lock of the store, which is let go of after the directory is gone: fields are dropped in their order.
    last: Option<File>,
}

/// The kinds of the events in the queue, in their order, and the pairs of each rewrite.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Events {
    pub kinds: Vec<&'static str>,
    pub pairs: Vec<Vec<(String, String)>>,
}

/// A drain that a hook started can still be at work or wait for its turn. The directory goes when no drain is at work, and
/// one that waits then finds no store and ends. A test that panics waits for them too, but not for ever.
impl Drop for World {
    fn drop(&mut self) {
        let has_store = fs::exists(format!("{}/store.git", self.register()));
        if !has_store.is_ok_and(|has_store| has_store) {
            return;
        }
        if !std::thread::panicking() {
            self.last = Some(self.hold_queue());
            return;
        }
        // A second panic would end the whole test program, so nothing here is one.
        let mut lock = File::options();
        let path = format!("{}/lock", self.register());
        self.last = lock.write(true).open(path).ok();
        let start = Instant::now();
        while let Some(lock) = &self.last
            && lock.try_lock().is_err()
            && start.elapsed().as_secs() < 10
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A command that was started and not waited for.
pub struct Started {
    since: Instant,
    pub running: Running,
    command: Command,
}

impl Started {
    /// Waits for the answer.
    pub fn end(mut self) -> Ran {
        let first = Child::from(self.running).wait_with_output().unwrap();
        let again = || said(self.command.output().unwrap());
        in_the_end(self.since, said(first), again)
    }
}

fn said(output: Output) -> Ran {
    let ran = Ran {
        status: u8::try_from(output.status.code().unwrap()).unwrap(),
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    };
    crate::assert_is_plain(&ran.out);
    crate::assert_is_plain(&ran.err);
    ran
}

impl World {
    pub fn new() -> World {
        World::with_format("sha1")
    }

    /// One in which people, agents and the program find this Git.
    pub fn with_git(git: &Path) -> World {
        let mut world = World::new();
        world.git = Some(git.parent().unwrap().to_path_buf());
        world
    }

    pub fn with_format(object_format: &str) -> World {
        let dir = TempDir::new();
        let world = World {
            env: Vec::new(),
            git: None,
            last: None,
            dir,
        };
        for name in ["home", "bin", "home/.claude", "home/.codex"] {
            fs::create_dir(world.dir.at(name)).unwrap();
        }
        // A copy, because a test takes it away. Another process makes it, for the reason that `put_program` has.
        let copied = Command::new("cp")
            .envs([crate::support::ceiling()])
            .args(["-p", crate::binary::PROGRAM, &world.program()])
            .status();
        assert!(copied.unwrap().success());
        let format = format!("--object-format={object_format}");
        let init = ["init", "-q", "--initial-branch=main", &format];
        git("/", &[&init[..], &[&world.code()]].concat());
        git(
            "/",
            &[&init[..], &["--bare", &world.dir.at("bare")]].concat(),
        );
        // Git's own work in the background would show up between two pictures of the files.
        for repository in [world.code(), world.dir.at("bare")] {
            git(&repository, &["config", "gc.auto", "0"]);
            git(&repository, &["config", "maintenance.auto", "false"]);
        }
        git(world.code(), &["remote", "add", "origin", "../bare"]);
        git(
            world.code(),
            &["commit", "-q", "--allow-empty", "-m", "first"],
        );
        world
    }

    pub fn code(&self) -> String {
        self.dir.at("code")
    }

    pub fn program(&self) -> String {
        self.dir.at("bin/gitregister")
    }

    pub fn hook(&self, name: &str) -> String {
        self.dir.at(&format!("code/.git/hooks/{name}"))
    }

    pub fn register(&self) -> String {
        self.dir.at("code/.git/register")
    }

    /// A command as this user runs it. Nothing of the environment of the test is there but a `PATH`, from which a
    /// `gitregister` that this machine may have is taken out.
    pub fn command(&self, program: &str, args: &[&str]) -> Command {
        let path = std::env::var_os("PATH").unwrap();
        let others = std::env::split_paths(&path).filter(|dir| !dir.join("gitregister").exists());
        let path = self.git.iter().cloned().chain(others);
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(self.code())
            .env_clear()
            .envs([crate::support::ceiling()])
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.dir.at("home"))
            .env("TMPDIR", self.dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "A U Thor")
            .env("GIT_AUTHOR_EMAIL", "author@example.com")
            .env("GIT_COMMITTER_NAME", "C O Mitter")
            .env("GIT_COMMITTER_EMAIL", "committer@example.com")
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null());
        command
    }

    /// Runs the program, and again while a drain that a hook started is at work for longer than it waits.
    pub fn run(&self, args: &[&str]) -> Ran {
        self.ran(self.command(&self.program(), args))
    }

    fn ran(&self, mut command: Command) -> Ran {
        let mut run = || said(command.output().unwrap());
        in_the_end(Instant::now(), run(), run)
    }

    /// Starts the program, and gives what waits for its answer. That is the one of [`World::run`].
    pub fn start(&self, args: &[&str]) -> Started {
        let mut command = self.command(&self.program(), args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        Started {
            since: Instant::now(),
            running: Running::start(&mut command),
            command,
        }
    }

    /// Runs the program, which has to do all that was asked, and gives what it printed.
    pub fn ok(&self, args: &[&str]) -> String {
        let ran = self.run(args);
        assert_eq!(
            (ran.status, ran.err.as_str()),
            (0, ""),
            "{args:?}: {}",
            ran.out
        );
        ran.out
    }

    pub fn try_git(&self, args: &[&str]) -> Output {
        self.command("git", args).output().unwrap()
    }

    /// Runs Git, which has to succeed and to print nothing.
    pub fn git(&self, args: &[&str]) {
        let output = self.try_git(args);
        let said = [output.stdout, output.stderr].concat();
        let said = String::from_utf8_lossy(&said);
        assert!(
            output.status.success() && said.is_empty(),
            "{args:?}: {said}"
        );
    }

    pub fn id(&self, name: &str) -> String {
        git(self.code(), &["rev-parse", name])
            .trim_end()
            .to_string()
    }

    /// Puts something at a path of this world, and makes it executable or not.
    pub fn put(&self, path: &str, text: &[u8], mode: u32) {
        put_program(path, text, mode);
    }

    /// Keeps the queue as it is: whoever wants to process it needs this lock.
    pub fn hold_queue(&self) -> File {
        let path = format!("{}/lock", self.register());
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .unwrap();
        lock.lock().unwrap();
        lock
    }

    /// The events since the last look, which are then gone.
    pub fn take(&self) -> Events {
        let directory = format!("{}/events", self.register());
        let mut found = Events::default();
        let Ok(entries) = fs::read_dir(&directory) else {
            return found;
        };
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names
            .filter(|name| EventName::parse(name).is_some())
            .collect();
        names.sort();
        for name in names {
            let path = format!("{directory}/{name}");
            let Ok(Parsed::Known(event)) = parse(&fs::read(&path).unwrap()) else {
                panic!("{name}");
            };
            found.kinds.push(match event.body() {
                Body::Commit(_) => "commit",
                Body::Session(_) => "session",
                Body::Pushed(_) => "pushed",
                Body::Rewrite(rewrite) => {
                    let pairs = rewrite.pairs.as_slice().iter();
                    let pairs = pairs.map(|(old, new)| (old.as_str().into(), new.as_str().into()));
                    found.pairs.push(pairs.collect());
                    "rewrite"
                }
            });
            fs::remove_file(path).unwrap();
        }
        found
    }

    /// Commits, amends, rebases three commits on another one and pushes, and gives the events that this has to leave.
    pub fn work(&self) -> Events {
        let mut pairs = Vec::new();
        self.git(&["commit", "-q", "--allow-empty", "-m", "one"]);
        let old = self.id("HEAD");
        self.git(&["commit", "-q", "--allow-empty", "--amend", "-m", "amended"]);
        pairs.push(vec![(old, self.id("HEAD"))]);
        self.git(&["checkout", "-q", "-b", "side"]);
        let mut old = Vec::new();
        for name in ["x", "y", "z"] {
            self.git(&["commit", "-q", "--allow-empty", "-m", name]);
            old.push(self.id("HEAD"));
        }
        self.git(&["checkout", "-q", "main"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "base"]);
        self.git(&["checkout", "-q", "side"]);
        self.git(&["rebase", "-q", "main"]);
        let new = ["HEAD~2", "HEAD~1", "HEAD"].map(|name| self.id(name));
        pairs.push(old.into_iter().zip(new).collect());
        self.git(&["push", "-q", "origin", "side"]);
        self.git(&["checkout", "-q", "main"]);
        self.git(&["branch", "-q", "-D", "side"]);
        self.git(&["push", "-q", "origin", ":side"]);
        let kinds = [
            "commit", "commit", "rewrite", // one, and amended
            "commit", "commit", "commit", "commit", // x, y, z, and base
            "commit", "commit", "commit", "rewrite", // the rebase
            "pushed", "pushed",
        ];
        let kinds = kinds.to_vec();
        Events { kinds, pairs }
    }

    /// Every file of the world but those of the register, with its content.
    pub fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = everything(self.dir.path().to_str().unwrap());
        files.retain(|path, _| !path.starts_with(self.register()));
        files
    }

    /// The hook files with their modes, and the configuration, byte for byte.
    pub fn installed(&self) -> BTreeMap<PathBuf, (Vec<u8>, u32)> {
        let mut files = everything(&self.dir.at("code/.git/hooks"));
        let config = PathBuf::from(self.dir.at("code/.git/config"));
        files.insert(config.clone(), fs::read(config).unwrap());
        let with_mode = files.into_iter().map(|(path, content)| {
            let mode = fs::symlink_metadata(&path).unwrap().permissions().mode();
            (path, (content, mode))
        });
        with_mode.collect()
    }
}

/// The first line of a hook for Bash that is run here: the one people write, or where there is no `/usr/bin/env` (the
/// sandbox of Nix) the path of the `bash` on `PATH`.
pub fn for_bash() -> String {
    if Path::new("/usr/bin/env").exists() {
        return "#!/usr/bin/env bash".to_string();
    }
    let path = std::env::var_os("PATH").unwrap();
    let mut files = std::env::split_paths(&path).map(|dir| dir.join("bash"));
    let bash = files.find(|file| file.is_file());
    format!("#!{}", bash.expect("a bash on PATH").display())
}

/// The text of a file.
pub fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap()
}

/// The lines of an output that begin with one of these words.
pub fn lines<'a>(out: &'a str, word: &str) -> Vec<&'a str> {
    let word = format!("  {word:<12} ");
    out.lines()
        .filter_map(|line| line.strip_prefix(&word))
        .collect()
}
