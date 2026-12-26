//! The table and everything that is made from it: parsing, the lists, the help of each command, the nearest name.

use std::ffi::OsString;

use register_cli::help;
use register_cli::parse::{options_of, parse};
use register_cli::table::{COMMANDS, Command, DIRECTORY, HELP, VERSION};
use register_host::HostError;
use register_host::fake::FakeHost;

use crate::machines::{fake, layout};
use crate::{Ran, run_as, run_on};

fn explain(arguments: &[&str]) -> Ran {
    let ran = run_on(arguments, &mut fake(FakeHost::new(), Ok(layout())));
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
    ran
}

/// The names in the list of commands that the help prints.
fn listed(help: &str) -> Vec<&str> {
    let (_, after) = help.split_once("\nCommands:\n").unwrap();
    let (list, _) = after.split_once("\n\n").unwrap();
    list.lines()
        .map(|line| line.split_whitespace().next().unwrap())
        .collect()
}

/// The least that a command has to be given: its name and what it requires.
fn least(command: &Command) -> Vec<&'static str> {
    let positionals = command.positionals.iter();
    let required = positionals.filter(|one| one.required);
    let values = required.map(|_| "/no/such/file");
    [command.name].into_iter().chain(values).collect()
}

/// A name with two letters exchanged that are not the same.
fn mistyped(name: &str) -> String {
    let mut letters: Vec<char> = name.chars().collect();
    let first = (1..letters.len() - 1).find(|at| letters[*at] != letters[at + 1]);
    let first = first.unwrap();
    letters.swap(first, first + 1);
    letters.into_iter().collect()
}

/// The exit status of each command when it is given what it requires, outside a repository and with a file that is not
/// there. `doctor` answers no; `help` needs nothing; `redact` never does what it was asked without `--check`; a hook and
/// the drain never fail.
const STATUS_NOWHERE: [(&str, u8); 26] = [
    ("init", 2),
    ("import", 2),
    ("link", 2),
    ("show", 2),
    ("log", 2),
    ("blame", 2),
    ("resolve", 2),
    ("sessions", 2),
    ("transcript", 2),
    ("unlink", 2),
    ("status", 2),
    ("doctor", 1),
    ("verify", 2),
    ("repair", 2),
    ("redact", 2),
    ("pause", 2),
    ("resume", 2),
    ("private", 2),
    ("allow", 2),
    ("share", 2),
    ("fetch", 2),
    ("sync", 2),
    ("uninstall", 2),
    ("hook", 0),
    ("drain", 0),
    ("help", 0),
];

// REQ-INST-005: a command that is in one of them and not in the others fails here.
#[test]
fn a_command_is_known_everywhere_or_nowhere() {
    let names: Vec<&str> = COMMANDS.iter().map(|command| command.name).collect();
    // The order in which a new user needs them.
    assert_eq!(
        names,
        [
            "init",
            "import",
            "link",
            "show",
            "log",
            "blame",
            "resolve",
            "sessions",
            "transcript",
            "unlink",
            "status",
            "doctor",
            "verify",
            "repair",
            "redact",
            "pause",
            "resume",
            "private",
            "allow",
            "share",
            "fetch",
            "sync",
            "uninstall",
            "hook",
            "drain",
            "help"
        ]
    );
    let list = explain(&["help"]).out;
    assert_eq!(listed(&list), names, "the list of commands");

    for command in COMMANDS {
        let name = command.name;
        // Parsing.
        let given: Vec<OsString> = least(command).into_iter().map(OsString::from).collect();
        let request = parse(COMMANDS, &given).unwrap();
        assert_eq!(request.command, Some(command));
        for end in 1..given.len() {
            assert!(parse(COMMANDS, &given[..end]).is_err(), "{name}");
        }
        // The list has its summary, and its own help all that it accepts.
        assert!(list.contains(command.summary), "{name}");
        let help = explain(&["help", name]).out;
        assert_eq!(explain(&[name, "--help"]).out, help);
        assert_eq!(explain(&["--help", name]).out, help);
        assert_eq!(explain(&[name, "-h"]).out, help);
        assert!(help.starts_with(&format!("Usage: gitregister {name}")));
        for option in options_of(Some(command)) {
            assert!(help.contains(option.name), "{name} {}", option.name);
            assert!(help.contains(option.summary), "{name} {}", option.name);
        }
        // A typing error, as a command and as the topic of `help`.
        let wrong = mistyped(name);
        for arguments in [vec![wrong.as_str()], vec!["help", &wrong]] {
            let ran = run_on(&arguments, &mut fake(FakeHost::new(), Ok(layout())));
            assert_eq!((ran.status, ran.out.as_str()), (2, ""));
            assert_eq!(
                ran.err,
                format!(
                    "gitregister: there is no command '{wrong}'. Did you mean '{name}'? Run 'gitregister help'.\n"
                )
            );
        }
        // Running: a command that needs a repository says that there is none, and `help` does not need one.
        let nowhere = Err(HostError::NotARepository {
            directory: "/x".to_string(),
        });
        let mut nowhere = fake(FakeHost::new(), nowhere);
        let ran = run_on(&least(command), &mut nowhere);
        let expected = STATUS_NOWHERE.iter().find(|(of, _)| *of == name);
        assert_eq!(Some(&(name, ran.status)), expected, "{}", ran.err);
    }
}

// REQ-INST-005: `--json` is accepted, listed and answered by the same commands.
#[test]
fn json_is_an_option_of_the_commands_that_say_so() {
    for command in COMMANDS {
        let help = explain(&["help", command.name]).out;
        assert_eq!(help.contains("--json"), command.json, "{}", command.name);
        let given = [least(command), vec!["--json"]].concat();
        let given: Vec<OsString> = given.into_iter().map(OsString::from).collect();
        assert_eq!(parse(COMMANDS, &given).is_ok(), command.json);
    }
    let with_json = COMMANDS.iter().filter(|command| command.json);
    let names: Vec<&str> = with_json.map(|command| command.name).collect();
    let without: Vec<&str> = COMMANDS
        .iter()
        .filter(|command| !command.json)
        .map(|command| command.name)
        .collect();
    assert_eq!(
        without,
        [
            "pause",
            "resume",
            "private",
            "allow",
            "uninstall",
            "hook",
            "drain",
            "help"
        ]
    );
    assert_eq!(names.len() + without.len(), COMMANDS.len());
}

// REQ-INST-005: the whole list on one screen, and every help readable on a narrow one.
#[test]
fn every_help_fits_on_a_screen() {
    for program in ["gitregister", "git-register"] {
        let run = |arguments: &[&str]| {
            run_as(
                program,
                arguments,
                Ok(&mut fake(FakeHost::new(), Ok(layout()))),
            )
            .out
        };
        let mut helps = vec![run(&[])];
        helps.extend(COMMANDS.iter().map(|command| run(&["help", command.name])));
        for help in helps {
            assert!(help.lines().count() < 40, "{help}");
            for line in help.lines() {
                assert!(line.chars().count() < 80, "{line}");
                assert_eq!(line.trim_end(), line);
            }
        }
    }
}

// REQ-INST-005
#[test]
fn the_list_is_what_one_gets_without_a_command() {
    let list = explain(&[]).out;
    for arguments in [vec!["--help"], vec!["-h"], vec!["help"], vec!["-C", "x"]] {
        assert_eq!(explain(&arguments).out, list, "{arguments:?}");
    }
    // The short form belongs to the help and to nothing else.
    assert!(list.contains("\n  -h, --help  Print the help"), "{list}");
    assert!(list.contains("\n  --version   Print the version"), "{list}");
    assert_eq!(list.matches("-h, ").count(), 1);
    for option in [&HELP, &VERSION, &DIRECTORY] {
        assert!(list.contains(option.name) && list.contains(option.summary));
    }
    assert!(list.contains("Run 'gitregister help <command>' to read about one command."));
}

// REQ-INST-005: the help shows the name that the program was called by.
#[test]
fn the_help_has_the_name_that_was_used() {
    let list = |called: &str| {
        run_as(
            called,
            &["help"],
            Ok(&mut fake(FakeHost::new(), Ok(layout()))),
        )
        .out
    };
    let own = list("gitregister");
    assert!(
        own.contains("Usage: gitregister [-C <dir>] <command>"),
        "{own}"
    );
    for called in ["git-register", "/usr/local/bin/git-register"] {
        let git = list(called);
        assert!(
            git.contains("Usage: git register [-C <dir>] <command>"),
            "{git}"
        );
        assert!(git.contains("Run 'git register help <command>'"));
        assert_eq!(listed(&git), listed(&own), "the same commands");
    }
    for called in ["", "/", "/tmp/git-register/other", "\u{1b}[2J"] {
        assert_eq!(list(called), own);
    }
}

// REQ-INST-005: arguments that a command takes are shown in its first line.
#[test]
fn the_usage_line_shows_the_arguments() {
    let first = |command: &'static Command| help::command(command, "x").remove(0);
    let lines: Vec<String> = COMMANDS.iter().map(first).collect();
    assert_eq!(
        lines,
        [
            "Usage: x init [<options>]",
            "Usage: x import <file> [<options>]",
            "Usage: x link <commit> <session> [<options>]",
            "Usage: x show <commit>... [<options>]",
            "Usage: x log [<range>] [<options>]",
            "Usage: x blame [<rev>] <file> [<options>]",
            "Usage: x resolve <commit>... [<options>]",
            "Usage: x sessions [<range>] [<options>]",
            "Usage: x transcript <session> [<options>]",
            "Usage: x unlink <commit> <session> [<options>]",
            "Usage: x status [<options>]",
            "Usage: x doctor [<options>]",
            "Usage: x verify [<options>]",
            "Usage: x repair [<options>]",
            "Usage: x redact <file> [<options>]",
            "Usage: x pause",
            "Usage: x resume",
            "Usage: x private <session>",
            "Usage: x allow <session>",
            "Usage: x share <remote> [<level>] [<options>]",
            "Usage: x fetch [<remote>] [<options>]",
            "Usage: x sync [<remote>] [<options>]",
            "Usage: x uninstall [<options>]",
            "Usage: x hook <name> [<arg>...]",
            "Usage: x drain",
            "Usage: x help [<command>]",
        ]
    );
}

// REQ-INST-005
#[test]
fn the_version_is_that_of_the_package() {
    let expected = format!("gitregister {}\n", env!("CARGO_PKG_VERSION"));
    for arguments in [vec!["--version"], vec!["status", "--version"]] {
        assert_eq!(explain(&arguments).out, expected);
    }
    let ran = run_as(
        "git-register",
        &["--version"],
        Ok(&mut fake(FakeHost::new(), Ok(layout()))),
    );
    assert_eq!(ran.out, expected);
}

// REQ-INST-005, ARCHITECTURE section 7.5: the help is text whatever else is given, the version has a document, and no
// command prints an empty one.
#[test]
fn the_help_is_text_and_the_version_has_a_document() {
    let version = format!("{{\"version\":\"{}\"}}\n", env!("CARGO_PKG_VERSION"));
    for arguments in [
        vec!["--version", "--json"],
        vec!["--json", "--version"],
        vec!["status", "--version", "--json"],
        vec!["status", "--json", "--version"],
    ] {
        assert_eq!(explain(&arguments).out, version, "{arguments:?}");
    }
    let help = explain(&["help", "status"]).out;
    for arguments in [
        vec!["status", "--help", "--json"],
        vec!["--json", "--help", "status"],
        vec!["status", "--json", "-h", "--version"],
        vec!["status", "--nope", "x", "--help"],
        vec!["status", "--help", "-C"],
        vec!["status", "--help", "--help"],
    ] {
        assert_eq!(explain(&arguments).out, help, "{arguments:?}");
    }
    let list = explain(&["help"]).out;
    for arguments in [
        vec!["--help", "--json"],
        vec!["nope", "--help"],
        vec!["--nope", "-h"],
    ] {
        assert_eq!(explain(&arguments).out, list, "{arguments:?}");
    }
}
