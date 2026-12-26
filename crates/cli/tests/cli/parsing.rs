//! The parser against a table that has everything a table can have, and against the real one.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

use register_cli::parse::{Refused, Request, UsageError, Value, parse};
use register_cli::table::{
    Action, COMMANDS, Command, DIRECTORY, HELP, JSON, Kind, Opt, Place, Positional, Purpose,
    VERSION,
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
        purpose: Purpose::Reading,
        is_daily: true,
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
    parse(TABLE, &os(arguments)).map_err(|refused| refused.error)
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

const fn one(name: &'static str, required: bool) -> Positional {
    Positional {
        place: text(name),
        required,
        repeats: false,
    }
}

/// Commands with an argument that can be left out, behind the one that cannot and before it.
const ORDERS: &[Command] = &[
    command(
        "share",
        &[one("remote", true), one("level", false)],
        &[],
        false,
    ),
    command("blame", &[one("rev", false), one("file", true)], &[], false),
];

// REQ-INST-005: the help would show an order that is refused when it is typed. The table alone says which one it is.
#[test]
fn arguments_stand_in_the_order_of_the_table() {
    let usage = |at: usize| register_cli::help::command(&ORDERS[at], "x").remove(0);
    assert_eq!(usage(0), "Usage: x share <remote> [<level>]");
    assert_eq!(usage(1), "Usage: x blame [<rev>] <file>");
    let list = register_cli::help::list(ORDERS, "x").join("\n");
    assert!(list.contains("\n  share <remote> [<level>]  "), "{list}");
    assert!(list.contains("\n  blame [<rev>] <file>      "), "{list}");
    let read = |arguments: &[&str]| {
        let read = parse(ORDERS, &os(arguments));
        let read = read.map(|request| request.positionals);
        read.map_err(|refused| refused.error)
    };
    for (command, required) in [("share", "remote"), ("blame", "file")] {
        let name = required;
        assert_eq!(
            read(&[command]),
            Err(UsageError::MissingArgument { name }),
            "{command}"
        );
        assert_eq!(read(&[command, "a"]), Ok(vec![txt("a")]));
        assert_eq!(read(&[command, "a", "b"]), Ok(vec![txt("a"), txt("b")]));
        let given = "c".to_string();
        let too_many = Err(UsageError::TooMany { given });
        assert_eq!(read(&[command, "a", "b", "c"]), too_many);
    }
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
        // The version has a document of its own, so it needs no command for it.
        (
            &["--json", "--version"],
            (None, vec![("--json", None), ("--version", None)], vec![]),
        ),
        // Whoever asks for the help gets it, whatever else is wrong (ARCHITECTURE section 7.5).
        (
            &["plain", "--help", "--nope", "x"],
            (Some("plain"), vec![("--help", None)], vec![]),
        ),
        (
            &["--help", "link", "-h", "--key"],
            (link, vec![("--help", None)], vec![]),
        ),
        (
            &["lnik", "link", "-h"],
            (None, vec![("--help", None)], vec![]),
        ),
    ];
    for (arguments, expected) in cases {
        assert_eq!(accepted(arguments), expected, "{arguments:?}");
    }
}

// REQ-INST-005: each is refused with what was wrong, and the nearest name when there is one.
#[test]
fn what_the_table_does_not_have_is_refused() {
    let cases: [(&[&str], &str); 28] = [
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
        (
            &["--version", "link", "--version"],
            "'--version' was given twice.",
        ),
        // The first of several problems is the one that is told.
        (
            &["link", "--nope", "c", "--all=1"],
            "'link' has no option '--nope'.",
        ),
        // `--help` is a value here, and no question.
        (
            &["link", "c", "--key", "--help", "--key", "-h"],
            "'--key' was given twice.",
        ),
        (&["link"], "the argument <commit> is missing."),
        (&["show", "a", "b"], "'b' is one argument too many."),
        (&["plain", "x"], "'x' is one argument too many."),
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
    let read = |arguments: &[OsString]| parse(TABLE, arguments).map_err(|refused| refused.error);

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

// REQ-INST-005: `--json` counts wherever it stands as an option: before `--`, and not as the value of another option.
#[test]
fn a_refused_line_can_ask_for_json() {
    let cases: [(&[&str], bool); 18] = [
        (&["link", "--json", "--nope"], true),
        (&["link", "--nope", "--json"], true),
        (&["--json", "--nope", "link"], true),
        (&["link", "--nope"], false),
        // Also when the command has no JSON, or there is none.
        (&["show", "--json"], true),
        (&["--json", "nope"], true),
        (&["nope", "--json"], true),
        (&["--json"], true),
        (&["link", "--nope", "--", "--json"], false),
        (&["plain", "--", "x", "--json"], false),
        // The four rows of the review: a value is no option, wherever it comes from.
        (&["-C", "--json", "link", "--nope"], false),
        (&["-C", "--", "link", "--json", "--nope"], true),
        (&["link", "--key", "--json", "--nope"], false),
        (&["link", "--key=", "--json", "--nope"], true),
        // A value stays one when its option is wrong for another reason, and an option that is not there takes none.
        (&["link", "--key", "a", "--key", "--json"], false),
        (&["show", "--key", "--json"], true),
        (&["link", "c", "--file"], false),
        (&["link", "--json=yes", "c"], false),
    ];
    for (arguments, expected) in cases {
        let Refused { request, .. } = *parse(TABLE, &os(arguments)).unwrap_err();
        assert_eq!(request.has(&JSON), expected, "{arguments:?}");
    }
}

// REQ-INST-005: what was read before the first problem is kept, and what comes after it too.
#[test]
fn a_refusal_keeps_what_was_read() {
    let refused = parse(TABLE, &os(&["link", "c", "--all", "--nope", "--key", "a"])).unwrap_err();
    assert_eq!(refused.request.command.unwrap().name, "link");
    assert_eq!(refused.request.positionals, [txt("c")]);
    let options: Vec<_> = refused
        .request
        .options
        .iter()
        .map(|(option, _)| option.name)
        .collect();
    assert_eq!(options, ["--all", "--key"]);
}

// REQ-NFR-006, REQ-NFR-008, ARCHITECTURE section 7.5: a word in a message has 64 characters at most as it is printed.
#[test]
fn a_repeated_argument_is_cut() {
    use register_render::terminal::Safe;
    let of = |text: &str| {
        let error = read(&["plain", text]).unwrap_err().to_string();
        let shown = Safe::escape(&error).as_str().to_string();
        let shown = shown.strip_prefix('\'').unwrap();
        shown
            .strip_suffix("' is one argument too many.")
            .unwrap()
            .to_string()
    };
    assert_eq!(of(&"a".repeat(64)), "a".repeat(64));
    assert_eq!(of(&"a".repeat(65)), format!("{}…", "a".repeat(64)));
    assert_eq!(of(&"é".repeat(100_000)), format!("{}…", "é".repeat(64)));
    // An escape is counted as it is printed, and never cut apart: ten of six characters and three letters are 63.
    let text = format!("abc{}", "\u{1b}".repeat(11));
    assert_eq!(of(&text), format!("abc{}…", "\\u{1b}".repeat(10)));
    assert_eq!(of(&"\u{1b}".repeat(10)), "\\u{1b}".repeat(10));

    let long = "x".repeat(5000);
    for (arguments, expected) in [
        (vec![long.clone()], "there is no command 'X…'."),
        (vec![format!("--{long}")], "there is no option '--Y…'."),
        (
            vec!["link".into(), format!("--{long}=a")],
            "'link' has no option '--Y…'.",
        ),
    ] {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let expected = expected
            .replace('X', &"x".repeat(64))
            .replace('Y', &"x".repeat(62));
        assert_eq!(read(&arguments).unwrap_err().to_string(), expected);
    }
    // The name that was meant is still found.
    let error = read(&["link", "--kye"]).unwrap_err().to_string();
    assert!(error.ends_with("Did you mean '--key'?"));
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
                assert_eq!(
                    parse(table, &again).as_ref(),
                    Ok(&request),
                    "{arguments:?} {again:?}"
                );
            }
            Err(refusal) => {
                let Refused { error, request } = *refusal;
                refused += 1;
                assert!(!error.to_string().is_empty());
                assert!(!request.has(&HELP), "{arguments:?}");
            }
        }
    }
    assert!(taken > 5_000 && refused > 5_000, "{taken} {refused}");
}
