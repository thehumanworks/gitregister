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

/// The headings of the whole list, each with its commands.
fn grouped(help: &str) -> Vec<(&str, Vec<&str>)> {
    let (_, after) = help.split_once("<command> [<options>]\n\n").unwrap();
    let (groups, _) = after.split_once("\n\nOptions of every command:\n").unwrap();
    let group = |group| {
        let (heading, list) = str::split_once(group, ":\n").unwrap();
        let names = list.lines().map(|line| line.split_whitespace().next());
        (heading, names.map(Option::unwrap).collect())
    };
    groups.split("\n\n").map(group).collect()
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
/// there. `doctor` answers no; `help` and `skills` need nothing; `redact` never does what it was asked without `--check`; a hook and
/// the drain never fail.
const STATUS_NOWHERE: [(&str, u8); COMMANDS.len()] = [
    ("init", 2),
    ("skills", 0),
    ("import", 2),
    ("scan", 2),
    ("link", 2),
    ("show", 2),
    ("log", 2),
    ("blame", 2),
    ("why", 2),
    ("stats", 2),
    ("export", 2),
    ("resolve", 2),
    ("sessions", 2),
    ("transcript", 2),
    ("serve", 2),
    ("mcp", 0),
    ("unlink", 2),
    ("status", 2),
    ("doctor", 1),
    ("verify", 2),
    ("check", 2),
    ("repair", 2),
    ("redact", 2),
    ("pause", 2),
    ("resume", 2),
    ("private", 2),
    ("allow", 2),
    ("share", 2),
    ("fetch", 2),
    ("sync", 2),
    ("forge", 2),
    ("purge", 2),
    ("scrub", 2),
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
            "skills",
            "import",
            "scan",
            "link",
            "show",
            "log",
            "blame",
            "why",
            "stats",
            "export",
            "resolve",
            "sessions",
            "transcript",
            "serve",
            "mcp",
            "unlink",
            "status",
            "doctor",
            "verify",
            "check",
            "repair",
            "redact",
            "pause",
            "resume",
            "private",
            "allow",
            "share",
            "fetch",
            "sync",
            "forge",
            "purge",
            "scrub",
            "uninstall",
            "hook",
            "drain",
            "help"
        ]
    );
    let list = explain(&["help", "--all"]).out;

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

// REQ-INST-005, ARCHITECTURE section 7.5: the short list has the commands that the specification names, and the whole one has
// each command once, under what it is for.
#[test]
fn the_commands_are_listed_in_two_tiers() {
    let daily = [
        "init",
        "status",
        "show",
        "log",
        "blame",
        "sessions",
        "transcript",
        "link",
        "unlink",
        "pause",
        "resume",
        "private",
        "share",
        "sync",
        "serve",
        "doctor",
        "uninstall",
        "help",
    ];
    let short = explain(&[]).out;
    let mut listed = listed(&short);
    listed.sort_unstable();
    let mut expected = daily.to_vec();
    expected.sort_unstable();
    assert_eq!(listed, expected);

    let whole = explain(&["help", "--all"]).out;
    let groups = grouped(&whole);
    assert_eq!(
        groups,
        [
            ("Setting up", vec!["init", "skills", "uninstall", "help"]),
            (
                "Reading",
                vec![
                    "show",
                    "log",
                    "blame",
                    "why",
                    "stats",
                    "export",
                    "sessions",
                    "transcript",
                    "serve",
                    "mcp"
                ]
            ),
            (
                "Recording",
                vec![
                    "import", "scan", "link", "resolve", "unlink", "pause", "resume"
                ]
            ),
            (
                "Sharing",
                vec![
                    "private", "allow", "share", "fetch", "sync", "forge", "purge", "scrub"
                ]
            ),
            (
                "Checking",
                vec!["status", "doctor", "verify", "check", "repair", "redact"]
            ),
            ("Called by hooks only", vec!["hook", "drain"]),
        ]
    );
    let mut every: Vec<&str> = groups.into_iter().flat_map(|(_, names)| names).collect();
    every.sort_unstable();
    let mut names: Vec<&str> = COMMANDS.iter().map(|command| command.name).collect();
    names.sort_unstable();
    assert_eq!(every, names);
    assert!(daily.iter().all(|name| every.contains(name)));
    // Every line of the short list is in the whole one, but for its columns.
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole: Vec<String> = whole.lines().map(words).collect();
    let (_, rows) = short.split_once("\nCommands:\n").unwrap();
    for row in rows.lines().take(daily.len()) {
        assert!(whole.contains(&words(row)), "{row}");
    }
}

// REQ-INST-005: `--all` is an option of `help` and of a `--help` without a command, wherever it stands, and no name.
#[test]
fn the_whole_list_can_be_asked_for() {
    for (program, own) in [
        ("gitregister", "gitregister"),
        ("git-register", "git register"),
    ] {
        let run = |arguments: &[&str]| {
            let ran = run_as(
                program,
                arguments,
                Ok(&mut fake(FakeHost::new(), Ok(layout()))),
            );
            (ran.status, ran.out, ran.err)
        };
        let whole = run(&["help", "--all"]);
        assert_eq!((whole.0, whole.2.as_str()), (0, ""));
        assert!(whole.1.contains(&format!("Usage: {own} [-C <dir>]")));
        let end = format!("\n\nRun '{own} help <command>' to read about one command.\n");
        assert!(whole.1.ends_with(&end), "{}", whole.1);
        for arguments in [
            vec!["help", "-a"],
            vec!["--all", "help"],
            vec!["-a", "help"],
            vec!["--help", "--all"],
            vec!["--all", "--help"],
            vec!["-h", "-a"],
        ] {
            assert_eq!(run(&arguments), whole, "{arguments:?}");
        }
        let short = run(&["help"]).1;
        assert!(short != whole.1);
        // A command that is broken over two lines could not be copied.
        let ends = format!("{end}Run '{own} help --all' to list every command.\n");
        assert!(short.ends_with(&ends), "{short}");

        // With the name of a command it is not clear what is meant, and without `help` nothing is.
        let refused = |arguments: &[&str]| {
            let (status, out, err) = run(arguments);
            assert_eq!((status, out.as_str()), (2, ""), "{arguments:?}");
            err
        };
        let words = format!(
            "gitregister: 'help --all' lists every command, so it takes no name. Run '{own} help --all' or '{own} help show'.\n"
        );
        for option in ["--all", "-a"] {
            assert_eq!(refused(&["help", option, "show"]), words);
            assert_eq!(refused(&["help", "show", option]), words);
            for arguments in [
                vec![option],
                vec![option, "show", "HEAD"],
                vec![option, "log"],
            ] {
                let expected = format!("there is no option '{option}'.");
                assert!(refused(&arguments).contains(&expected), "{arguments:?}");
            }
        }
        assert!(refused(&["help", "--", "--all"]).contains("there is no command '--all'."));
        // The help of a command that has the option itself is its own.
        let of_show = run(&["help", "show"]);
        assert_eq!(run(&["show", "--all", "--help"]), of_show);
        assert_eq!(run(&["help", "--all", "--help"]), run(&["help", "help"]));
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
            "skills",
            "export",
            "serve",
            "mcp",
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

// REQ-INST-005: breaking the text into lines loses no word of it.
#[test]
fn every_word_of_the_help_is_printed() {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for command in COMMANDS {
        let help = words(&explain(&["help", command.name]).out);
        for paragraph in command.help {
            let paragraph = words(&paragraph.replace("{program}", "gitregister"));
            assert!(help.contains(&paragraph), "{}: {paragraph}", command.name);
        }
    }
    let about = "gitregister records AI coding-agent sessions and links them to the Git commits they produced. Usage: ";
    assert!(words(&explain(&[]).out).starts_with(about));
}

// REQ-SERVE-003, REQ-INST-005: where a name can lead to a server of somebody else, the help says to use the address, here and
// at the far end of a forwarded port. The command for that is on one line, so that it can be copied.
#[test]
fn the_help_of_serve_names_the_address() {
    let help = explain(&["help", "serve"]).out;
    let text = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("with 127.0.0.1 and not localhost"), "{help}");
    assert_eq!(help.matches("localhost").count(), 1, "{help}");
    let command = "'ssh -L 7788:127.0.0.1:7788 <host>'";
    assert!(help.lines().any(|line| line.contains(command)), "{help}");
}

// REQ-MCP-001, REQ-MCP-002, REQ-MCP-003
#[test]
fn mcp_launch_options_and_consent() {
    let help = explain(&["help", "mcp"]).out;
    let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "2026-07-28",
        "stdio",
        "127.0.0.1",
        "Authorization: Bearer",
        "forward",
        "commit_sessions",
        "list_sessions",
        "read_transcript",
        "--transcripts",
    ] {
        assert!(words.contains(part), "{help}");
    }
    for options in [
        &["mcp", "--port", "0"][..],
        &["mcp", "--http", "--port", "65536"],
        &["mcp", "--http", "--port", "-1"],
        &["mcp", "--http", "--port", "secret"],
        &["mcp", "--transcripts", "--transcripts"],
        &["mcp", "other-repository"],
    ] {
        let mut machine = fake(FakeHost::new(), Ok(layout()));
        let ran = run_on(options, &mut machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{options:?}");
        assert!(!ran.err.contains("secret") && !ran.err.is_empty());
        assert!(machine.calls.is_empty());
    }
}

// REQ-MCP-003, REQ-NFR-006
#[test]
fn mcp_needs_a_key_and_a_free_port() {
    use crate::disturbed::Disturbed;
    use std::net::{Ipv4Addr, TcpListener};

    let directory = crate::TempDir::new();
    let mut machine = Disturbed::new(directory.path());
    machine.has_no_random_source = true;
    let ran = run_on(&["mcp", "--http"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("key"));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let ran = run_on(&["mcp", "--http", "--port", &port], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains(&port));
}

// REQ-MCP-003, REQ-NFR-006
#[test]
fn mcp_stops_on_failed_output() {
    use std::io::{self, ErrorKind, Write};
    struct Fails(Vec<u8>, Option<ErrorKind>);
    impl Write for Fails {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            let kind = self.1.take().expect("a failed flush must not be retried");
            Err(io::Error::new(kind, "secret"))
        }
    }
    for args in [&["mcp"][..], &["mcp", "--http"]] {
        let start = crate::Start {
            called: "git-register".as_ref(),
            arguments: &args.iter().map(OsString::from).collect::<Vec<_>>(),
            is_terminal: false,
        };
        // A full slice returns Ok(0). write_all creates WriteZero outside the output wrapper.
        let mut machine = fake(FakeHost::new(), Ok(layout()));
        machine.input = Box::new(&b"{\n"[..]);
        let mut full: &mut [u8] = &mut [];
        let mut err = Vec::new();
        assert_eq!(
            crate::run(&start, |_| Ok(&mut machine), &mut full, &mut err),
            2
        );
        assert!(String::from_utf8(err).unwrap().contains("output"));
        assert!(machine.calls.is_empty());
        for (kind, status) in [
            (ErrorKind::BrokenPipe, 0),
            (ErrorKind::StorageFull, 2),
            (ErrorKind::Interrupted, 2),
        ] {
            let mut machine = fake(FakeHost::new(), Ok(layout()));
            machine.input = Box::new(&b"{\n"[..]);
            let (mut out, mut err) = (Fails(Vec::new(), Some(kind)), Vec::new());
            assert_eq!(
                crate::run(&start, |_| Ok(&mut machine), &mut out, &mut err),
                status
            );
            let line = std::str::from_utf8(&out.0).unwrap();
            assert_eq!(line.lines().count(), 1);
            assert!(line.ends_with('\n'));
            if args.contains(&"--http") {
                assert!(line.starts_with("http://127.0.0.1:"));
                assert!(line.contains("/mcp Authorization: Bearer "));
            } else {
                assert!(line.contains("-32700"));
            }
            assert!(machine.calls.is_empty());
            let err = String::from_utf8(err).unwrap();
            assert_eq!(err.is_empty(), status == 0);
            assert!(!err.contains("secret") && !err.contains("Bearer"));
        }
    }
}

// REQ-MCP-003, REQ-NFR-006
#[test]
fn mcp_does_not_repeat_an_input_error() {
    struct Broken;
    impl std::io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("secret"))
        }
    }
    let mut machine = fake(FakeHost::new(), Ok(layout()));
    machine.input = Box::new(Broken);
    let ran = run_on(&["mcp"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("input") && !ran.err.contains("secret"));
    assert!(machine.calls.is_empty());
}

// REQ-QUERY-004, DECISIONS D79: what can still be wrong is said where somebody reads what the words mean.
#[test]
fn the_help_of_why_says_what_can_be_wrong() {
    let help = explain(&["help", "why"]).out;
    let text = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "'exact' can still be wrong for a line that a call replaced and somebody put back",
        "has the old and the new text in one string",
        "equal to a part of a line in the call, or in a patch but for one blank before it",
        "under a longer path which neither the commit of the line nor the commit that the blame started from has as a file under that very name",
        "one of another repository, reached by another case of its letters, never committed, or committed after the commit of the line and gone again",
    ] {
        assert!(text.contains(part), "{help}");
    }
}

// REQ-INST-005: the short list on one screen, and every help readable on a narrow one.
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
        for help in &helps {
            assert!(help.lines().count() < 40, "{help}");
        }
        helps.push(run(&["help", "--all"]));
        for help in helps {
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
            "Usage: x skills [<verb>] [<name>] [<options>]",
            "Usage: x import <file> [<options>]",
            "Usage: x scan [<options>]",
            "Usage: x link <commit> <session> [<options>]",
            "Usage: x show <commit>... [<options>]",
            "Usage: x log [<range>] [<options>]",
            "Usage: x blame [<rev>] <file> [<options>]",
            "Usage: x why [<rev>] <file>:<line> [<options>]",
            "Usage: x stats [<range>] [<options>]",
            "Usage: x export [<range>] [<options>]",
            "Usage: x resolve <commit>... [<options>]",
            "Usage: x sessions [<range>] [<options>]",
            "Usage: x transcript <session> [<options>]",
            "Usage: x serve [<options>]",
            "Usage: x mcp [<options>]",
            "Usage: x unlink <commit> <session> [<options>]",
            "Usage: x status [<options>]",
            "Usage: x doctor [<options>]",
            "Usage: x verify [<options>]",
            "Usage: x check <range> [<options>]",
            "Usage: x repair [<options>]",
            "Usage: x redact <file> [<options>]",
            "Usage: x pause",
            "Usage: x resume",
            "Usage: x private <session>",
            "Usage: x allow <session>",
            "Usage: x share <remote> [<level>] [<options>]",
            "Usage: x fetch [<remote>] [<options>]",
            "Usage: x sync [<remote>] [<options>]",
            "Usage: x forge <what> [<target>] [<options>]",
            "Usage: x purge <session> [<options>]",
            "Usage: x scrub <session> [<options>]",
            "Usage: x uninstall [<options>]",
            "Usage: x hook <name> [<arg>...]",
            "Usage: x drain",
            "Usage: x help [<command>] [<options>]",
        ]
    );
}

// REQ-INST-005
#[test]
fn the_version_is_that_of_the_package() {
    let revision = option_env!("GITREGISTER_REV").filter(|id| !id.is_empty());
    let extra = revision.map_or_else(String::new, |id| format!(" ({id})"));
    let expected = format!("gitregister {}{extra}\n", env!("CARGO_PKG_VERSION"));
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
