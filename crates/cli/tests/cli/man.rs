//! The installed manuals and the help of the executable (REQ-INST-005).

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

use register_cli::parse::options_of;
use register_cli::table::{COMMANDS, HELP_SHORT};

use crate::{TempDir, plain_env};

const WRITER: &str = env!("CARGO_BIN_EXE_gitregister-man");
const ALIAS: &str = env!("CARGO_BIN_EXE_git-register");

/// Runs a program without a shell, outside every repository, with no settings of this user.
fn here(name: impl AsRef<std::ffi::OsStr>, dir: &TempDir) -> Command {
    let mut command = Command::new(name);
    command
        .current_dir(dir.path())
        .env_clear()
        .envs(plain_env(dir.path()));
    command
}

fn read(command: &mut Command) -> String {
    let result = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(result.status.success(), "{command:?}: {result:?}");
    String::from_utf8(result.stdout).unwrap()
}

fn manuals(dir: &TempDir) -> String {
    // A path that would break an unquoted shell command.
    let root = dir.at("the team's manuals");
    read(here(WRITER, dir).arg(Path::new(&root).join("man1")));
    root
}

// REQ-INST-005. The installed directory agrees with the entire table and the parser.
#[test]
fn every_command_and_only_its_options_are_in_the_manual() {
    let dir = TempDir::new();
    let root = manuals(&dir);
    let pages = Path::new(&root).join("man1");
    let overview = fs::read_to_string(pages.join("git-register.1")).unwrap();
    for heading in ["COMMANDS", "FILES", "CONFIGURATION", "EXIT STATUS"] {
        assert!(overview.contains(&format!(".SH {heading}\n")), "{heading}");
    }
    assert_eq!(fs::read_dir(&pages).unwrap().count(), COMMANDS.len() + 1);
    for command in COMMANDS {
        let name = command.name;
        assert!(overview.contains(&format!("\n.B {name}\n")), "{name}");
        let path = pages.join(format!("git-register-{name}.1"));
        let page = fs::read_to_string(&path).unwrap().replace(r"\-", "-");
        for heading in [
            "NAME",
            "SYNOPSIS",
            "DESCRIPTION",
            "OPTIONS",
            "EXIT STATUS",
            "SEE ALSO",
        ] {
            assert!(
                page.contains(&format!(".SH {heading}\n")),
                "{name} {heading}"
            );
        }
        assert!(page.contains(&format!("git register {name}")), "{name}");
        let options = page
            .split_once(".SH OPTIONS\n")
            .unwrap()
            .1
            .split_once(".SH ")
            .unwrap()
            .0;
        let mut flags: Vec<_> = options
            .lines()
            .filter_map(|line| line.strip_prefix(".B "))
            .flat_map(str::split_whitespace)
            .filter(|word| word.starts_with('-'))
            .map(|word| word.trim_end_matches(','))
            .collect();
        let mut expected: Vec<_> = options_of(Some(command))
            .map(|option| option.name)
            .collect();
        flags.sort_unstable();
        expected.push(HELP_SHORT);
        expected.sort_unstable();
        assert_eq!(flags, expected, "{name}");
    }
}

// REQ-INST-005. Check the roff as read by mandoc, including the main page.
#[test]
fn every_manual_passes_mandoc() {
    let dir = TempDir::new();
    let root = manuals(&dir);
    let paths = fs::read_dir(Path::new(&root).join("man1"))
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let output = here("mandoc", &dir)
        .args(["-T", "lint"])
        .args(paths)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

// REQ-INST-005. Git looks up the main page itself and passes a subcommand's --help to git-register.
#[test]
fn git_opens_the_right_manual_and_the_executable_keeps_its_own_help() {
    let dir = TempDir::new();
    let root = manuals(&dir);
    let bin = Path::new(ALIAS).parent().unwrap();
    let path = env::join_paths(
        std::iter::once(bin.to_path_buf()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let old = env::var_os("GITREGISTER_OLD_GIT").expect("GITREGISTER_OLD_GIT is not set");
    let git = [OsString::from("git"), old];
    for git in git {
        for (args, title) in [
            (&["help", "register"][..], "git-register(1)"),
            (&["register", "--help"], "git-register(1)"),
            (&["register", "show", "--help"], "git-register-show(1)"),
        ] {
            let text = read(
                here(&git, &dir)
                    .args(args)
                    .env("PATH", &path)
                    .env("MANPATH", &root)
                    .env("MANPAGER", "cat")
                    .env("TERM", "dumb")
                    .env("MANWIDTH", "110"),
            );
            assert!(
                text.to_ascii_lowercase().contains(title),
                "{git:?} {args:?}: {text}"
            );
        }
    }
    let expected = register_cli::help::command(
        register_cli::table::find(COMMANDS, "show").unwrap(),
        "gitregister",
    )
    .join("\n");
    let actual = read(
        here(crate::binary::PROGRAM, &dir)
            .args(["show", "--help"])
            .env("GIT_EXEC_PATH", bin)
            .env("MANPATH", &root)
            .env("MANPAGER", "cat"),
    );
    assert_eq!(actual, format!("{expected}\n"));
}

// REQ-INST-005. A source installation without manuals still has working help.
#[test]
fn help_has_a_fallback_and_never_passes_an_unknown_name_to_man() {
    let dir = TempDir::new();
    let help = |name: &str| {
        let mut command = here(ALIAS, &dir);
        command
            .args([name, "--help"])
            .env("GIT_EXEC_PATH", "git-core")
            .env("PATH", dir.path());
        command
    };
    assert!(read(&mut help("show")).starts_with("Usage: git register show "));
    crate::support::put_program(dir.at("man"), "#!/bin/sh\necho called > marker\n", 0o755);
    let output = help("unknown").output().unwrap();
    assert!(!dir.path().join("marker").exists(), "{output:?}");
}

// REQ-INST-005. An install step cannot silently write to the wrong place.
#[test]
fn manual_writer_needs_one_writable_destination() {
    let dir = TempDir::new();
    for args in [&[][..], &["one", "two"], &[WRITER]] {
        let output = here(WRITER, &dir).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(!output.stderr.is_empty());
    }
}
