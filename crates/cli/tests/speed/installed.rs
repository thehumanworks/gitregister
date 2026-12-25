//! The hooks as they are installed: the shell text around the program, in each of the three ways, beside a repository
//! that has none of it.

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::support::{TempDir, git, make_repository};
use crate::{BOUND, PERSON, PROGRAM, STRICT, TIMES, milliseconds, percentile, turn};

/// How often each is measured when the times do not count: enough to see that it works.
const FEW_TIMES: usize = 5;

const HOOKS: [&str; 4] = [
    "prepare-commit-msg",
    "post-commit",
    "post-rewrite",
    "pre-push",
];

/// A repository, whether it has a hook of somebody for each name, and how `init` is asked there, if it is.
type Case = (&'static str, bool, Option<&'static [&'static str]>);

const CASES: [Case; 5] = [
    ("no hooks", false, None),
    ("own files", false, Some(&["init", "--no-agents"])),
    (
        "configuration",
        false,
        Some(&["init", "--no-agents", "--hooks", "config"]),
    ),
    ("a hook of somebody", true, None),
    (
        "lines in that hook",
        true,
        Some(&["init", "--no-agents", "--hooks", "files"]),
    ),
];

struct Repository {
    name: &'static str,
    code: String,
    is_installed: bool,
}

impl Repository {
    fn new(dir: &TempDir, number: usize, (name, has_hooks, init): Case) -> Repository {
        let code = dir.at(&format!("code-{number}"));
        make_repository(&code, "sha1");
        git(&code, &["config", "gc.auto", "0"]);
        git(&code, &["config", "maintenance.auto", "false"]);
        if has_hooks {
            for hook in HOOKS {
                let path = format!("{code}/.git/hooks/{hook}");
                fs::create_dir_all(format!("{code}/.git/hooks")).unwrap();
                fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let repository = Repository {
            name,
            is_installed: init.is_some(),
            code,
        };
        if let Some(args) = init {
            let status = repository.command(PROGRAM, args).status().unwrap();
            assert!(status.success());
        }
        // A rebase is under way, so the drains that the hooks start leave every event.
        fs::create_dir(format!("{}/.git/rebase-merge", repository.code)).unwrap();
        repository
    }

    fn command(&self, program: &str, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&self.code)
            .env_clear()
            .envs([crate::support::ceiling()])
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "A U Thor")
            .env("GIT_AUTHOR_EMAIL", "author@example.com")
            .env("GIT_COMMITTER_NAME", "C O Mitter")
            .env("GIT_COMMITTER_EMAIL", "committer@example.com")
            .envs(PERSON)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// The hook alone, without the Git that calls it.
    fn hook(&self, name: &str, args: &[&str]) -> Option<Command> {
        let file = format!("{}/.git/hooks/{name}", self.code);
        if fs::exists(&file).unwrap() {
            return Some(self.command(&file, args));
        }
        let key = format!("hook.gitregister-{name}.command");
        let text = self.command("git", &["config", &key]);
        let text = { text }.stdout(Stdio::piped()).output().unwrap();
        if text.stdout.is_empty() {
            return None;
        }
        // As Git does it: the arguments follow the command.
        let text = String::from_utf8(text.stdout).unwrap();
        let text = format!("{} \"$@\"", text.trim_end());
        Some(self.command("/bin/sh", &[&["-c", &text, "sh"], args].concat()))
    }

    fn events(&self) -> usize {
        fs::read_dir(format!("{}/.git/register/events", self.code)).map_or(0, Iterator::count)
    }
}

fn time(command: &mut Command) -> Duration {
    let start = Instant::now();
    let status = command.status().unwrap();
    let time = start.elapsed();
    assert!(status.success(), "{command:?}");
    time
}

fn row(name: &str, times: &[Duration]) {
    let of = |percent| milliseconds(percentile(times, percent));
    println!(
        "{name:<42} median {:5.1} ms, 95th percentile {:5.1} ms",
        of(50),
        of(95)
    );
}

// REQ-NFR-004: what a commit and a rewrite take longer because of `init`.
#[test]
fn the_installed_hooks_return_quickly() {
    let _turn = turn();
    let is_strict = std::env::var_os(STRICT).is_some();
    let times = if is_strict { TIMES } else { FEW_TIMES };
    let dir = TempDir::new();
    let repositories = CASES.iter().enumerate();
    let repositories: Vec<Repository> = repositories
        .map(|(number, case)| Repository::new(&dir, number, *case))
        .collect();
    let pairs = dir.at("pairs");
    let pair = |number| format!("{number:040x} {:040x}\n", number + (1_u64 << 40));
    fs::write(&pairs, (0..1000).map(pair).collect::<String>()).unwrap();

    // They take turns, so that whatever else the machine does is the same for all.
    let mut slow = Vec::new();
    let mut commits = [const { Vec::new() }; CASES.len()];
    for number in 0..times {
        for (repository, commits) in repositories.iter().zip(&mut commits) {
            let file = format!("{}/file", repository.code);
            fs::write(file, number.to_string()).unwrap();
            let add = repository.command("git", &["add", "file"]).status();
            assert!(add.unwrap().success());
            commits.push(time(
                &mut repository.command("git", &["commit", "-q", "-m", "x"]),
            ));
        }
    }
    for (repository, commits) in repositories.iter().zip(&commits) {
        row(&format!("git commit, {}", repository.name), commits);
        let expected = if repository.is_installed { times } else { 0 };
        assert_eq!(repository.events(), expected, "{}", repository.name);
    }

    let amend: &[&str] = &["amend"];
    let message: &[&str] = &[".git/COMMIT_EDITMSG", "message"];
    for (hook, args, leaves) in [
        ("prepare-commit-msg", message, 0),
        ("post-commit", &[], 1),
        ("post-rewrite", amend, 4),
    ] {
        let mut alone = Vec::new();
        let mut installed = [const { Vec::new() }; CASES.len()];
        let before: Vec<usize> = repositories.iter().map(Repository::events).collect();
        for _ in 0..times {
            // The program without any shell, in a repository of its own way.
            let program = &repositories[1];
            let mut direct = program.command(PROGRAM, &[&["hook", hook], args].concat());
            alone.push(time(direct.stdin(File::open(&pairs).unwrap())));
            for (repository, installed) in repositories.iter().zip(&mut installed) {
                if let Some(mut command) = repository.hook(hook, args) {
                    installed.push(time(command.stdin(File::open(&pairs).unwrap())));
                }
            }
        }
        row(&format!("{hook}, the program alone"), &alone);
        for (at, repository) in repositories.iter().enumerate().skip(1) {
            row(&format!("{hook}, {}", repository.name), &installed[at]);
            let calls = usize::from(repository.is_installed) + usize::from(at == 1);
            let events = repository.events() - before[at];
            assert_eq!(events, times * leaves * calls, "{}", repository.name);
            let slowest = percentile(&installed[at], 95);
            if repository.is_installed && slowest >= BOUND {
                slow.push((hook, repository.name, slowest));
            }
        }
    }
    for repository in repositories.iter().filter(|one| one.is_installed) {
        assert!(!fs::exists(format!("{}/.git/register/log", repository.code)).unwrap());
    }
    if is_strict {
        assert_eq!(slow, [], "not under {BOUND:?}");
    }
}
