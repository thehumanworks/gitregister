//! The parser against a table that has everything a table can have, and against the real one.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

use register_cli::parse::{Request, UsageError, Value, asks_for_json, parse};
use register_cli::table::{
    Action, COMMANDS, Command, DIRECTORY, HELP, JSON, Kind, Opt, Place, Positional, VERSION,
};

const fn text(name: &'static str) -> Place {
    let kind = Kind::Text;
    Place { name, kind }
}

const KEY: Opt = Opt {
    name: "--key",
    value: Some(text("key")),
    repeats: false,
    summary: "",
};
const TAG: Opt = Opt {
    name: "--tag",
    value: Some(text("tag")),
    repeats: true,
    summary: "",
};
const FILE: Opt = Opt {
    name: "--file",
    value: Some(Place {
        name: "file",
        kind: Kind::Path,
    }),
    repeats: false,
    summary: "",
};
const ALL: Opt = Opt {
    name: "--all",
    value: None,
    repeats: false,
    summary: "",
};

const fn command(
    name: &'static str,
    positionals: &'static [Positional],
    options: &'static [Opt],
    json: bool,
) -> Command {
    Command {
        name,
        action: Action::Help,
        summary: "",
        positionals,
        options,
        json,
        help: &[],
    }
}

/// A table of the tests: a command with every kind of option, one that needs arguments, one with nothing.
const TABLE: &[Command] = &[
    command(
        "link",
        &[
            Positional {
                place: text("commit"),
                required: true,
                repeats: false,
            },
            Positional {
                place: Place {
                    name: "path",
                    kind: Kind::Path,
                },
                required: false,
                repeats: true,
            },
        ],
        &[KEY, TAG, FILE, ALL],
        true,
    ),
    command(
        "show",
        &[Positional {
            place: text("what"),
            required: false,
            repeats: false,
        }],
        &[],
        false,
    ),
    command("plain", &[], &[], false),
];

fn os(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

fn read(arguments: &[&str]) -> Result<Request<'static>, UsageError> {
    parse(TABLE, &os(arguments))
}

fn txt(text: &str) -> Value {
    Value::Text(text.to_string())
}

fn path(text: &str) -> Value {
    Value::Path(text.into())
}

/// The command, the options and the rest of what was accepted.
type Read = (
    Option<&'static str>,
    Vec<(&'static str, Option<Value>)>,
    Vec<Value>,
);

fn accepted(arguments: &[&str]) -> Read {
    let request = read(arguments).unwrap_or_else(|error| panic!("{arguments:?}: {error}"));
    let options = request.options.into_iter();
    (
        request.command.map(|command| command.name),
        options
            .map(|(option, value)| (option.name, value))
            .collect(),
        request.positionals,
    )
}

// REQ-INST-005
#[test]
fn options_and_arguments_are_read_by_the_table() {
    let link = Some("link");
    let cases: Vec<(&[&str], Read)> = vec![
        (&[], (None, vec![], vec![])),
        (&["plain"], (Some("plain"), vec![], vec![])),
        (&["--", "plain"], (Some("plain"), vec![], vec![])),
        (
            &["link", "c", "--key", "a"],
            (link, vec![("--key", Some(txt("a")))], vec![txt("c")]),
        ),
        (
            &["link", "--key=a=b", "c"],
            (link, vec![("--key", Some(txt("a=b")))], vec![txt("c")]),
        ),
        (
            &["link", "--key=", "c"],
            (link, vec![("--key", Some(txt("")))], vec![txt("c")]),
        ),
        // The argument after an option is its value, whatever it looks like.
        (
            &["link", "--key", "--all", "c"],
            (link, vec![("--key", Some(txt("--all")))], vec![txt("c")]),
        ),
        (
            &["link", "--key", "--", "c"],
            (link, vec![("--key", Some(txt("--")))], vec![txt("c")]),
        ),
        (
            &["link", "--tag", "1", "c", "--tag=2", "--all"],
            (
                link,
                vec![
                    ("--tag", Some(txt("1"))),
                    ("--tag", Some(txt("2"))),
                    ("--all", None),
                ],
                vec![txt("c")],
            ),
        ),
        (
            &["link", "c", "--", "--all", "--"],
            (link, vec![], vec![txt("c"), path("--all"), path("--")]),
        ),
        (&["link", "-"], (link, vec![], vec![txt("-")])),
        (&["link", ""], (link, vec![], vec![txt("")])),
        // The options of every command stand on both sides, and `--json` before one that has it.
        (
            &["-C", "a", "--json", "link", "c", "-C", "b"],
            (
                link,
                vec![
                    ("-C", Some(path("a"))),
                    ("--json", None),
                    ("-C", Some(path("b"))),
                ],
                vec![txt("c")],
            ),
        ),
        (&["-h"], (None, vec![("--help", None)], vec![])),
        // What is only explained does not need its arguments.
        (&["link", "--help"], (link, vec![("--help", None)], vec![])),
        (
            &["--version", "link"],
            (link, vec![("--version", None)], vec![]),
        ),
    ];
    for (arguments, expected) in cases {
        assert_eq!(accepted(arguments), expected, "{arguments:?}");
    }
}

// REQ-INST-005: each is refused with what was wrong, and the nearest name when there is one.
#[test]
fn what_the_table_does_not_have_is_refused() {
    let cases: [(&[&str], &str); 27] = [
        (
            &["lnik"],
            "there is no command 'lnik'. Did you mean 'link'?",
        ),
        (&["other"], "there is no command 'other'."),
        (&[""], "there is no command ''."),
        (&["-"], "there is no command '-'."),
        (
            &["LINK"],
            "there is no command 'LINK'. Did you mean 'link'?",
        ),
        (&["--key", "a", "link"], "there is no option '--key'."),
        (
            &["link", "--kye", "a"],
            "'link' has no option '--kye'. Did you mean '--key'?",
        ),
        (
            &["link", "--kye=a"],
            "'link' has no option '--kye'. Did you mean '--key'?",
        ),
        // No short forms and no abbreviations.
        (
            &["link", "--al"],
            "'link' has no option '--al'. Did you mean '--all'?",
        ),
        (&["link", "-a"], "'link' has no option '-a'."),
        (&["link", "-Cdir"], "'link' has no option '-Cdir'."),
        (&["link", "-C=dir"], "'link' has no option '-C=dir'."),
        (&["link", "-hh"], "'link' has no option '-hh'."),
        (&["show", "--key", "a"], "'show' has no option '--key'."),
        (&["show", "--json"], "'show' has no option '--json'."),
        (&["--json", "show"], "'show' has no option '--json'."),
        (&["--json"], "'--json' needs a command."),
        (
            &["link", "c", "--key"],
            "'--key' needs a value: --key <key>.",
        ),
        (&["-C"], "'-C' needs a value: -C <dir>."),
        (&["link", "--all=yes"], "'--all' takes no value."),
        (&["link", "--all="], "'--all' takes no value."),
        (
            &["link", "--key=a", "--key", "a"],
            "'--key' was given twice.",
        ),
        (&["--help", "link", "-h"], "'--help' was given twice."),
        (&["link"], "the argument <commit> is missing."),
        (&["show", "a", "b"], "'b' is one argument too many."),
        (&["plain", "x"], "'x' is one argument too many."),
        (
            &["plain", "--help", "--nope"],
            "'plain' has no option '--nope'.",
        ),
    ];
    for (arguments, expected) in cases {
        let error = read(arguments).unwrap_err();
        assert_eq!(error.to_string(), expected, "{arguments:?}");
    }
}

// REQ-INST-005: a path may have any bytes, a text may not.
#[test]
fn only_a_path_may_be_no_text() {
    let bad = |start: &str| OsString::from_vec([start.as_bytes(), b"\xff\xfe"].concat());
    let read = |arguments: &[OsString]| parse(TABLE, arguments);

    let request = read(&["-C".into(), bad("a")]).unwrap();
    assert_eq!(request.options[0].1, Some(Value::Path(bad("a"))));
    let request = read(&["link".into(), "c".into(), bad("--file=")]).unwrap();
    assert_eq!(request.options[0].1, Some(Value::Path(bad(""))));
    let request = read(&["link".into(), "c".into(), bad("p")]).unwrap();
    assert_eq!(request.positionals[1], Value::Path(bad("p")));

    let cases: [(&[OsString], &str); 5] = [
        (
            &["link".into(), bad("--key=")],
            "<key> has to be UTF-8 text, and '\u{fffd}\u{fffd}' is not.",
        ),
        (
            &["link".into(), "--key".into(), bad("k")],
            "<key> has to be UTF-8 text, and 'k\u{fffd}\u{fffd}' is not.",
        ),
        (
            &["link".into(), bad("c")],
            "<commit> has to be UTF-8 text, and 'c\u{fffd}\u{fffd}' is not.",
        ),
        (
            &[bad("link")],
            "there is no command 'link\u{fffd}\u{fffd}'. Did you mean 'link'?",
        ),
        (&[bad("--x")], "there is no option '--x\u{fffd}\u{fffd}'."),
    ];
    for (arguments, expected) in cases {
        assert_eq!(read(arguments).unwrap_err().to_string(), expected);
    }
}

// REQ-INST-005
#[test]
fn a_request_answers_for_its_options() {
    let request = read(&["link", "c", "--tag=1", "--all", "--tag=2"]).unwrap();
    assert!(request.has(&ALL) && request.has(&TAG));
    assert!(!request.has(&KEY) && !request.has(&HELP));
    assert_eq!(
        request.values(&TAG).collect::<Vec<_>>(),
        [&txt("1"), &txt("2")]
    );
    assert_eq!(request.values(&ALL).count(), 0);
}

// REQ-INST-005: whoever asks for JSON gets it for a refusal too, when the command has it.
#[test]
fn a_refused_line_can_ask_for_json() {
    let cases: [(&[&str], bool); 7] = [
        (&["link", "--json", "--nope"], true),
        (&["--json", "--nope", "link"], true),
        (&["link", "--nope"], false),
        (&["show", "--json"], false),
        (&["--json", "nope"], false),
        (&["link", "--", "--json"], false),
        (&["--json"], false),
    ];
    for (arguments, expected) in cases {
        let arguments = os(arguments);
        assert_eq!(asks_for_json(TABLE, &arguments), expected, "{arguments:?}");
    }
}

/// The arguments that say what a request holds.
fn arguments_of(request: &Request) -> Vec<OsString> {
    let bytes = |value: &Value| match value {
        Value::Text(text) => text.into(),
        Value::Path(path) => path.clone(),
    };
    let mut arguments: Vec<OsString> = Vec::new();
    arguments.extend(request.command.map(|command| command.name.into()));
    for (option, value) in &request.options {
        arguments.push(option.name.into());
        arguments.extend(value.as_ref().map(bytes));
    }
    arguments.push("--".into());
    arguments.extend(request.positionals.iter().map(bytes));
    arguments
}

// REQ-INST-005: for generated arguments the parser never panics, and what it accepts says the same when it is written
// out and read again.
#[test]
fn what_is_accepted_survives_being_written_out() {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let options = [&KEY, &TAG, &FILE, &ALL, &JSON, &HELP, &VERSION, &DIRECTORY];
    let words = [
        "a",
        "",
        "-",
        "--",
        "=",
        "-h",
        "-x",
        "--key=",
        "--json",
        "\u{1b}[2J",
    ];
    let commands = ["link", "show", "plain", "help", "status", "init", "doctor"];
    let (mut taken, mut refused) = (0, 0);
    for round in 0..40_000 {
        let table = [TABLE, COMMANDS][round % 2];
        let mut arguments = Vec::new();
        for _ in 0..next(7) {
            let mut bytes = match next(6) {
                0 | 1 => commands[next(commands.len())].as_bytes().to_vec(),
                2 | 3 => options[next(options.len())].name.as_bytes().to_vec(),
                4 => words[next(words.len())].as_bytes().to_vec(),
                _ => (0..next(4)).map(|_| next(255) as u8 + 1).collect(),
            };
            if next(6) == 0 {
                bytes.push(b'=');
                bytes.extend(words[next(words.len())].bytes());
            }
            arguments.push(OsString::from_vec(bytes));
        }
        match parse(table, &arguments) {
            Ok(request) => {
                taken += 1;
                let again = arguments_of(&request);
                assert_eq!(parse(table, &again), Ok(request), "{arguments:?} {again:?}");
            }
            Err(error) => {
                refused += 1;
                assert!(!error.to_string().is_empty());
            }
        }
    }
    assert!(taken > 5_000 && refused > 5_000, "{taken} {refused}");
}
