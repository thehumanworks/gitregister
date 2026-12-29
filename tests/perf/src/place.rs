//! Where a program is started: a repository of the fixture, and an environment that nothing of the caller leaks into.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use e2e::text;

/// What went wrong, for the person who runs this.
pub type Error = String;

/// The programs that are measured.
#[derive(Clone, Debug)]
pub struct Programs {
    /// The built `gitregister`.
    pub register: PathBuf,
    /// The directory of a `git` that goes before those on `PATH`.
    pub git: Option<PathBuf>,
}

/// A repository below `root`, which also has the home directory of its person.
#[derive(Clone, Debug)]
pub struct Place {
    pub root: PathBuf,
    pub code: PathBuf,
    pub programs: Programs,
    /// The directory whose `git` writes down each start, while a run is counted.
    pub counting: Option<PathBuf>,
}

impl Place {
    pub fn new(root: &Path, code: &str, programs: &Programs) -> Place {
        Place {
            root: root.to_path_buf(),
            code: root.join(code),
            programs: programs.clone(),
            counting: None,
        }
    }

    /// The same place for what only prepares a run, so that it is not counted.
    pub fn quietly(&self) -> Place {
        Place {
            counting: None,
            ..self.clone()
        }
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// A path in the register.
    pub fn register(&self, name: &str) -> PathBuf {
        self.code.join(".git/register").join(name)
    }

    /// `program` in this repository. Only what stands here is in its environment: no `GIT_*` variable of the caller, no
    /// marker of an agent.
    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Command {
        let caller = std::env::var_os("PATH").unwrap_or_default();
        let first = self.counting.iter().chain(&self.programs.git).cloned();
        let path = std::env::join_paths(first.chain(std::env::split_paths(&caller)));
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&self.code)
            .env_clear()
            .env("PATH", path.unwrap_or(caller))
            .env("HOME", self.home())
            // No repository above the fixture is found from inside it.
            .env("GIT_CEILING_DIRECTORIES", &self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.home().join(".gitconfig"))
            .env("GIT_AUTHOR_NAME", "Ada Example")
            .env("GIT_AUTHOR_EMAIL", "ada@example.com")
            .env("GIT_COMMITTER_NAME", "Ada Example")
            .env("GIT_COMMITTER_EMAIL", "ada@example.com")
            .stdin(Stdio::null());
        command
    }

    pub fn register_command(&self, args: &[&str]) -> Command {
        self.command(&self.programs.register, args)
    }

    /// Runs Git and gives what it printed.
    pub fn git(&self, args: &[&str]) -> Result<String, Error> {
        output(self.command("git", args))
    }

    /// The same with standard input from a file.
    pub fn git_with(&self, args: &[&str], input: &Path) -> Result<String, Error> {
        let mut command = self.command("git", args);
        command.stdin(open(input)?);
        output(command)
    }

    /// Runs `gitregister` and gives what it printed.
    pub fn ask(&self, args: &[&str]) -> Result<String, Error> {
        output(self.register_command(args))
    }

    /// The names of the events that wait.
    pub fn events(&self) -> usize {
        let names = std::fs::read_dir(self.register("events"));
        let names = names.into_iter().flatten().flatten();
        names.filter(|one| one.file_name() != "failed").count()
    }

    /// The drains that the hooks started here and that still run.
    pub fn drains(&self) -> Result<Vec<u32>, Error> {
        let mut command = self.command("ps", &["-axww", "-o", "pid=,args="]);
        command.current_dir("/");
        let wanted = format!("{} drain", self.programs.register.display());
        let listed = output(command)?;
        let lines = listed
            .lines()
            .filter_map(|line| line.trim().split_once(' '));
        let lines = lines.filter(|(_, args)| args.trim() == wanted);
        Ok(lines.filter_map(|(pid, _)| pid.parse().ok()).collect())
    }

    /// Waits until no drain is at work, so that what a run left does not cost the next one.
    pub fn settle(&self) -> Result<(), Error> {
        let start = Instant::now();
        while !self.drains()?.is_empty() {
            if start.elapsed() > LONGEST {
                return Err(format!("a drain does not end in {}", self.code.display()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }
}

/// Nothing that is waited for takes longer.
pub const LONGEST: Duration = Duration::from_secs(120);

pub fn open(path: &Path) -> Result<File, Error> {
    File::open(path).map_err(|why| format!("cannot read {}: {why}", path.display()))
}

/// The path without symbolic links. It has to be there.
pub fn absolute(path: &Path) -> Result<PathBuf, Error> {
    let found = path.canonicalize();
    found.map_err(|why| format!("{}: {why}", path.display()))
}

pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<(), Error> {
    std::fs::write(path, bytes).map_err(|why| format!("cannot write {}: {why}", path.display()))
}

pub fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|why| format!("cannot read {}: {why}", path.display()))
}

pub fn make_dir(path: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(path).map_err(|why| format!("cannot make {}: {why}", path.display()))
}

/// Runs a command to its end. Any status but 0 is an error.
pub fn output(mut command: Command) -> Result<String, Error> {
    let run = command.output();
    let run = run.map_err(|why| format!("cannot start {}: {why}", shown(&command)))?;
    if !run.status.success() {
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        return Err(format!("{}: {}\n{said}", shown(&command), run.status));
    }
    Ok(String::from_utf8_lossy(&run.stdout).into_owned())
}

pub fn shown(command: &Command) -> String {
    let program = Path::new(command.get_program());
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    let args = command.get_args().map(|arg| arg.to_string_lossy());
    let words: Vec<_> = std::iter::once(name).chain(args).collect();
    let dir = command.get_current_dir().map(text).unwrap_or_default();
    format!("{}    (in {dir})", words.join(" "))
}
