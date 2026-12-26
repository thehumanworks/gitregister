//! The shell text of `core::install`, run: by the shells of the dev shell, and by Git as a hook. A script stands in for
//! `gitregister`; it records what it is given, prints to both streams and fails.

mod by_git;
mod by_shells;
#[path = "../../../host/tests/support/running.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod running;
#[path = "../../../host/tests/support/mod.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod support;

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use register_core::install::Change;
use register_core::install::Program;
use register_core::install::git::{Hook, add};
use running::not_reaped;
use support::{TempDir, put_program};

/// Names of directories that a shell reads in its own way when they are not quoted.
const DIRECTORIES: [&str; 7] = [
    "plain",
    "a space",
    "it's",
    "a \"quote\"",
    "$HOME `x` $(x)",
    "''\\'",
    "-n * ~ # é;&",
];

/// Writes an executable script.
fn write_script(path: &Path, text: &[u8]) {
    put_program(path, text, 0o755);
}

/// How long a command may take. The longest ones take about a second, but on a machine that runs several gates at once a
/// Git command without any hook was seen to take 25 seconds.
const LONGEST: Duration = Duration::from_secs(60);

/// Runs `command` with `input`, which it does not have to read, and checks that nothing that it started is still there
/// afterwards. A command that does not end in time is stopped with everything that it started; `what` is then in the
/// message.
fn output(command: &mut Command, input: &[u8], what: &str) -> Output {
    let deadline = Instant::now() + LONGEST;
    let command = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn().unwrap();
    let group = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    let written = in_thread(move || {
        let _ = stdin.write_all(&input);
    });
    let stdout = read(child.stdout.take().unwrap());
    let stderr = read(child.stderr.take().unwrap());

    let left = || deadline.saturating_duration_since(Instant::now());
    let ended = || -> Option<Output> {
        let stdout = stdout.recv_timeout(left()).ok()?;
        let stderr = stderr.recv_timeout(left()).ok()?;
        written.recv_timeout(left()).ok()?;
        let status = wait_until(left(), || child.try_wait().unwrap())?;
        Some(Output {
            status,
            stdout,
            stderr,
        })
    };
    let Some(output) = { ended }() else {
        signal(group, "KILL");
        child.wait().unwrap();
        panic!("still running after {LONGEST:?}: {what}");
    };
    let is_gone = wait_until(LONGEST / 4, || (!signal(group, "0")).then_some(()));
    if is_gone.is_none() {
        let not_reaped = not_reaped(&[format!("-{group}")]);
        signal(group, "KILL");
        panic!("ended and left a process behind: {what}{not_reaped}");
    }
    output
}

/// Sends a signal to every process of a group, and says whether there is one. The signal `0` only asks.
fn signal(group: u32, name: &str) -> bool {
    let kill = format!("kill -s {name} -- -{group} 2>/dev/null");
    let done = Command::new("/bin/sh")
        .envs([support::ceiling()])
        .args(["-c", &kill])
        .status();
    done.unwrap().success()
}

/// What `ask` gives, as soon as it gives something, or `None` when the time is over.
fn wait_until<T>(time: Duration, mut ask: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + time;
    loop {
        let answer = ask();
        if answer.is_some() || Instant::now() >= deadline {
            return answer;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn in_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || sender.send(work()));
    receiver
}

fn read(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    in_thread(move || {
        let mut all = Vec::new();
        from.read_to_end(&mut all).unwrap();
        all
    })
}

/// What a script was given: its arguments, a line each, and its input.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Given {
    arguments: String,
    input: Vec<u8>,
}

/// A place where scripts record what they are given.
struct Record(PathBuf);

impl Record {
    fn new(dir: &TempDir, name: &str) -> Record {
        let path = dir.path().join(name);
        fs::create_dir(&path).unwrap();
        Record(path)
    }

    /// The lines of a script that record one run, with its input if `reads`.
    fn lines(&self, reads: bool) -> String {
        let place = self.0.to_str().unwrap();
        let read = if reads { "cat" } else { ":" };
        format!(
            "n=$(ls '{place}' | wc -l | tr -d ' ')\n\
             mkdir '{place}'/$n\n\
             for argument in \"$@\"; do printf '%s\\n' \"$argument\"; done >'{place}'/$n/arguments\n\
             {read} >'{place}'/$n/input\n"
        )
    }

    /// A program that records, prints and fails.
    fn program(&self, reads: bool) -> String {
        let lines = self.lines(reads);
        format!("#!/bin/sh\n{lines}echo noise\necho noise >&2\nexit 1\n")
    }

    /// Every run so far, in order, and an empty record after it.
    fn take(&self) -> Vec<Given> {
        let mut runs = Vec::new();
        while let Ok(arguments) =
            fs::read_to_string(self.0.join(format!("{}/arguments", runs.len())))
        {
            let input = fs::read(self.0.join(format!("{}/input", runs.len()))).unwrap();
            runs.push(Given { arguments, input });
        }
        fs::remove_dir_all(&self.0).unwrap();
        fs::create_dir(&self.0).unwrap();
        runs
    }
}

/// `PATH` without a `gitregister` that may be installed on this machine, and with `first` before it.
fn path_with(first: Option<&Path>) -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap();
    let others = std::env::split_paths(&path).filter(|dir| !dir.join("gitregister").exists());
    let all = first.map(Path::to_path_buf).into_iter().chain(others);
    std::env::join_paths(all).unwrap()
}

/// The five shells by name: those of the dev shell, where a missing one is an error, or without Nix those of the machine.
fn shells() -> Vec<(&'static str, PathBuf)> {
    let is_dev_shell = std::env::var_os("GITREGISTER_DEVSHELL").is_some();
    let path = std::env::var_os("PATH").unwrap();
    let find = |name: &str| {
        let mut files = std::env::split_paths(&path).map(|dir| dir.join(name));
        files.find(|file| file.is_file() && (!is_dev_shell || file.starts_with("/nix/store")))
    };
    let mut shells = Vec::new();
    for name in ["sh", "bash", "dash", "zsh", "ksh"] {
        match find(name) {
            Some(file) => shells.push((name, file)),
            None if is_dev_shell => panic!("{name} is missing in the dev shell (flake.nix)"),
            None => eprintln!("not tested, because this machine does not have it: {name}"),
        }
    }
    shells
}

/// Runs `test` for every shell, all at the same time.
fn in_each_shell(test: impl Fn(&(&'static str, PathBuf)) + Sync) {
    let shells = shells();
    std::thread::scope(|scope| {
        for shell in &shells {
            scope.spawn(|| test(shell));
        }
    });
}

/// The bytes of the hook file with the lines, from a file that is there or not.
fn with_lines(file: Option<&[u8]>, hook: Hook, program: &Program) -> Vec<u8> {
    match add(file, hook, program) {
        Ok(Change::Write(new)) => new,
        other => panic!("{other:?}"),
    }
}

fn program_at(path: &Path) -> Program {
    Program::at(path.to_str().unwrap()).unwrap()
}

/// A command with nothing of the environment of the test but a `PATH`. The other variable is one that every session on NixOS
/// has: without it each `zsh` there reads the settings of the system first (`/etc/zshenv`), which put another `PATH` in the
/// place of this one.
fn bare(program: impl AsRef<OsStr>, path: &OsStr, temporary: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .envs([support::ceiling()])
        .env("PATH", path)
        .env("__NIXOS_SET_ENVIRONMENT_DONE", "1")
        .env("TMPDIR", temporary)
        .env("HOME", "/dev/null");
    command
}
