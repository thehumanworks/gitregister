//! ARCHITECTURE §7.5: the commands as a person or a script meets them.

use e2e::{
    Format, Json, Repo, Sandbox, Started, Transcript, link_record, put_program, sha256, text,
    void_record,
};

/// The commands that exist, with the options that the specification or the program's own help gives them.
const COMMANDS: [(&str, &[&str]); 7] = [
    ("init", &[]),
    ("skills", &["list", "load", "install", "--agent"]),
    ("status", &["--json"]),
    ("doctor", &["--json"]),
    ("import", &["--provider", "--json"]),
    ("scan", &["--since", "--dry-run", "--json"]),
    ("redact", &["--check", "--json"]),
];

fn imported(sandbox: &Sandbox, repo: &Repo, session: &str) -> String {
    let file = Transcript::new("my-agent", session)
        .cwd(&repo.dir)
        .prompt("Hello")
        .save(&sandbox.path(&format!("{session}.jsonl")));
    repo.register(&["import", &file]).ok();
    file
}

/// The outcome of one check of `doctor --json`.
#[track_caller]
fn check<'a>(document: &'a Json, name: &str) -> &'a Json {
    let checks = document.at("checks").items();
    checks
        .iter()
        .find(|check| check.at("check").text() == name)
        .unwrap_or_else(|| panic!("no check {name} in {document:?}"))
}

// ---------------------------------------------------------------------------------------------------- names and help

// REQ-INST-005: `git register …` would not be found, or behave in another way than `gitregister …`.
#[test]
fn both_names_do_the_same() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    repo.git_register(&["init"]).ok();
    repo.git_register(&["import", &file]).ok();
    repo.store().assert_sound();
    for args in [
        &["status"][..],
        &["status", "--json"],
        &["redact", "--check", &file],
        &["import", &file, "--json"],
    ] {
        let (one, other) = (repo.register(args), repo.git_register(args));
        assert_eq!(
            (one.status, one.out(), one.err()),
            (other.status, other.out(), other.err()),
            "{args:?}"
        );
    }
    // Messages name the program that was called, so the two may differ in nothing but that.
    let (one, other) = (repo.register(&["bogus"]), repo.git_register(&["bogus"]));
    one.refused(2);
    other.refused(2);
}

// REQ-INST-005: a person who asks for help would get an error, or the help would not name an option that exists.
#[test]
fn every_command_has_help() {
    let sandbox = Sandbox::new();
    // Help needs no repository.
    let dir = sandbox.path("nowhere");
    std::fs::create_dir_all(&dir).unwrap();
    let program = sandbox.env.register(&dir, &["--help"]);
    program.ok();
    assert!(program.err().is_empty(), "{}", program.describe());
    for args in [&["-h"][..], &["help"]] {
        assert_eq!(
            sandbox.env.register(&dir, args).ok().out(),
            program.out(),
            "{args:?}"
        );
    }
    let list = sandbox.env.register(&dir, &["help", "--all"]);
    list.ok();
    for (command, options) in COMMANDS {
        assert!(
            list.out().contains(command),
            "the list of every command does not name {command}"
        );
        let help = sandbox.env.register(&dir, &[command, "--help"]);
        help.ok();
        assert!(help.err().is_empty(), "{}", help.describe());
        for line in help.out().lines() {
            assert!(line.chars().count() < 80, "{command} help too wide: {line}");
        }
        for option in options.iter().chain(&["--help"]) {
            assert!(
                help.out().contains(option),
                "no {option}\n{}",
                help.describe()
            );
        }
        for args in [&["help", command][..], &[command, "-h"]] {
            assert_eq!(
                sandbox.env.register(&dir, args).ok().out(),
                help.out(),
                "{args:?}"
            );
        }
    }
}

// REQ-INST-005: a person who starts would not find the first commands, or would find those that only hooks call.
#[test]
fn the_short_list_is_for_people() {
    let sandbox = Sandbox::new();
    let help = sandbox.env.register(&sandbox.path("home"), &["--help"]);
    let list = help.ok().out();
    // A command stands at the start of its line, two spaces in.
    let names: Vec<&str> = list
        .lines()
        .filter_map(|line| line.strip_prefix("  ")?.split(' ').next())
        .collect();
    for command in ["init", "show", "serve"] {
        assert!(names.contains(&command), "no {command}\n{list}");
    }
    for command in ["hook", "drain", "skills"] {
        assert!(!names.contains(&command), "{command}\n{list}");
    }
}

// REQ-INST-005: help under the name `git-register` would tell a person to type another program's name.
#[test]
fn help_shows_the_name_it_was_called_by() {
    let sandbox = Sandbox::new();
    let link = sandbox.env.bin().join("git-register");
    let run = |args: &[&str]| {
        let mut command = sandbox.env.command(&link, &sandbox.path("home"));
        command.args(args);
        Started::new(command, b"").wait().ok().out()
    };
    for args in [&["--help"][..], &["status", "--help"]] {
        let help = run(args);
        assert!(
            help.contains("git register") || help.contains("git-register"),
            "{help}"
        );
        assert!(!help.contains("Usage: gitregister"), "{help}");
        assert!(
            sandbox
                .env
                .register(&sandbox.path("home"), args)
                .ok()
                .out()
                .contains("Usage: gitregister")
        );
    }
}

// ------------------------------------------------------------------------------------------------- wrong arguments

// REQ-INST-005: a typing error would be taken for something else, or leave the person without the right word.
#[test]
fn an_unknown_command_or_option_is_refused_with_the_nearest_name() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let cases: [(&[&str], &str); 7] = [
        (&["statsu"], "stats"),
        (&["docter"], "doctor"),
        (&["imprt", "x"], "import"),
        (&["status", "--jsno"], "--json"),
        (&["doctor", "--jso"], "--json"),
        (&["import", "--provder", "x", "y"], "--provider"),
        (&["redact", "--chek", "x"], "--check"),
    ];
    for (args, nearest) in cases {
        repo.register_watched(args)
            .refused(2)
            .says(&format!("'{nearest}'"));
    }
    for args in [
        &["status", "extra"][..],
        &["init", "extra"],
        &["import"],
        &["redact", "--check"],
        &["import", "a", "--provider"],
    ] {
        repo.register_watched(args).refused(2);
    }
}

// REQ-NFR-008, REQ-INST-005: an argument that a script passes on (a branch name, a title) would steer the terminal
// (ARCHITECTURE §7.5).
#[test]
fn an_argument_in_a_message_is_escaped() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let hidden = "a\u{1b}[31m\u{7}\u{9b}\n\tb";
    for args in [
        &[hidden][..],
        &["status", &format!("--{hidden}")],
        &["status", hidden],
        &["import", hidden],
    ] {
        let run = repo.register(args);
        run.refused(2)
            .is_safe_for_a_terminal()
            .says("\\u{1b}")
            .says("\\u{9b}");
        assert_eq!(
            run.err().trim_end().lines().count(),
            1,
            "the argument broke the line\n{}",
            run.describe()
        );
    }
}

// REQ-NFR-008, REQ-INST-005: an argument would look like another one, because some of its characters show nothing or
// change the order of their neighbours (ARCHITECTURE §7.5 with the list of §7.6).
#[test]
fn an_argument_with_invisible_characters_shows_them() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for c in [
        '\u{ad}',
        '\u{61c}',
        '\u{180e}',
        '\u{200b}',
        '\u{202e}',
        '\u{2028}',
        '\u{2060}',
        '\u{2066}',
        '\u{feff}',
        '\u{fff9}',
        '\u{e0041}',
    ] {
        let hidden = format!("sta{c}tus");
        for args in [
            &[hidden.as_str()][..],
            &["status", &format!("--{hidden}")],
            &["import", &hidden],
        ] {
            let shown = format!("\\u{{{:x}}}", c as u32);
            repo.register(args)
                .refused(2)
                .is_safe_for_a_terminal()
                .says(&shown);
        }
    }
}

// REQ-INST-005: a whole file that was pasted as an argument would fill the screen (ARCHITECTURE §7.5: cut to 64
// characters).
#[test]
fn a_long_argument_in_a_message_is_cut() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let long = "x".repeat(5_000);
    let mut problems = Vec::new();
    for args in [
        &[long.as_str()][..],
        &["status", &format!("--{long}")],
        &["status", &long],
    ] {
        let run = repo.register(args);
        run.refused(2);
        if run.all().contains(&"x".repeat(65)) {
            problems.push(run.err().chars().take(120).collect::<String>());
        }
    }
    assert!(
        problems.is_empty(),
        "more than 64 characters are repeated:\n{}",
        problems.join("\n")
    );
}

// REQ-NFR-008: a directory or a file with a name made for it would steer the terminal of the person who looks.
#[test]
fn a_path_is_escaped_for_the_terminal() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("evil \u{1b}]0;title\u{7} \u{202e}gpj");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    for args in [
        &["init"][..],
        &["import", &file],
        &["status"],
        &["doctor"],
        &["import", "no \u{1b}[2J file"],
        &["redact", "--check", "no \u{200b} file"],
    ] {
        repo.register(args)
            .assert_no_panic()
            .is_safe_for_a_terminal();
    }
    // In JSON the path is the real one, for a program.
    let status = repo.register(&["status", "--json"]);
    status.ok().is_safe_for_a_terminal();
    let path = repo.store().path;
    assert!(
        status.json().strings().contains(&text(&path)),
        "{:?}",
        status.json()
    );
}

// REQ-NFR-008: output in a file or a pipe would hold colour codes.
#[test]
fn output_that_is_no_terminal_has_no_colour() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for args in [&["status"][..], &["doctor"], &["--help"], &["bogus"]] {
        let run = repo.env.register_with(
            &repo.dir,
            args,
            &[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")],
        );
        run.assert_no_panic().is_safe_for_a_terminal();
    }
}

// ----------------------------------------------------------------------------------------------------------- --json

// REQ-QUERY-006: a script would get text, two documents, or a document without the reason of a failure.
#[test]
fn json_is_one_document_with_an_error_only_at_status_2() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = imported(&sandbox, &repo, "run_1");
    let secret = Transcript::new("my-agent", "run_2")
        .prompt(&["DB_PASS", "WORD=abcdefghij"].concat())
        .save(&sandbox.path("s.jsonl"));
    let answers: [(&[&str], i32); 5] = [
        (&["status", "--json"], 0),
        (&["doctor", "--json"], 0),
        (&["import", &file, "--json"], 0),
        (&["redact", "--check", &file, "--json"], 0),
        (&["redact", "--check", &secret, "--json"], 1),
    ];
    for (args, status) in answers {
        let run = repo.register(args);
        assert_eq!(
            run.status(status).json().get("error"),
            None,
            "{}",
            run.describe()
        );
        assert!(
            !run.json().keys().is_empty(),
            "an empty document\n{}",
            run.describe()
        );
    }
    // `--json` counts wherever it stands, also when the error is about another argument.
    let errors: [&[&str]; 8] = [
        &["import", "missing.jsonl", "--json"],
        &["import", "--json", "missing.jsonl"],
        &["--json", "import", "missing.jsonl"],
        &["import", "--json"],
        &["status", "--json", "--bogus"],
        &["status", "--bogus", "--json"],
        &["status", "extra", "--json"],
        &["redact", "--json", "--check", "missing.jsonl"],
    ];
    for args in errors {
        let run = repo.register(args);
        assert!(
            !run.status(2).json().at("error").text().is_empty(),
            "{}",
            run.describe()
        );
    }
    // Outside a repository.
    let nowhere = sandbox.path("nowhere");
    std::fs::create_dir_all(&nowhere).unwrap();
    let run = sandbox.env.register(&nowhere, &["status", "--json"]);
    assert!(
        !run.status(2).json().at("error").text().is_empty(),
        "{}",
        run.describe()
    );
}

// REQ-QUERY-006: a script that mistypes a command would get an empty output to parse (ARCHITECTURE §7.5: "`--json` counts
// when it stands anywhere among the arguments as an option").
#[test]
fn json_errors_do_not_depend_on_the_command() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let mut problems = Vec::new();
    for args in [
        &["nosuch", "--json"][..],
        &["--json", "nosuch"],
        &["--json"],
        &["init", "--json", "extra"],
    ] {
        let run = repo.register(args);
        let has_error = Json::parse(&run.out()).is_ok_and(|json| json.get("error").is_some());
        if run.status != Some(2) || !has_error {
            problems.push(run.describe());
        }
    }
    assert!(
        problems.is_empty(),
        "no document with an error:\n{}",
        problems.join("\n")
    );
}

// REQ-QUERY-006: a file whose name is `--json`, or the value of another option, would switch the output.
#[test]
fn json_after_two_dashes_or_as_a_value_is_no_option() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&["import", "--", "--json"]).refused(2);
    Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&repo.dir.join("--json"));
    let run = repo.register(&["import", "--", "--json"]);
    run.ok();
    assert!(Json::parse(&run.out()).is_err(), "{}", run.describe());
    repo.register(&["import", "missing.jsonl", "--provider", "--json"])
        .refused(2);
}

// REQ-INST-005, REQ-QUERY-006: `--version --json` would give a script no document, and `--help` with other options no help.
#[test]
fn version_as_json_and_help_as_text() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let mut problems = Vec::new();
    for args in [&["--version", "--json"][..], &["--json", "--version"]] {
        let run = repo.register(args);
        let version = Json::parse(&run.out())
            .ok()
            .and_then(|json| json.get("version").cloned());
        if run.status != Some(0) || version != Some(Json::Text("0.1.0".to_string())) {
            problems.push(run.describe());
        }
    }
    for (args, plain) in [
        (&["--help", "--json"][..], &["--help"][..]),
        (&["--json", "--help"], &["--help"]),
        (&["status", "--help", "--json"], &["status", "--help"]),
        (&["status", "--json", "--help"], &["status", "--help"]),
        (&["status", "--bogus", "--help"], &["status", "--help"]),
    ] {
        let (run, plain) = (repo.register(args), repo.register(plain));
        if run.status != Some(0) || run.out() != plain.out() {
            problems.push(run.describe());
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// ---------------------------------------------------------------------------------------------------- closed output

// REQ-INST-005: `git register status | head -1` would end with a panic or an error. ARCHITECTURE §7.5: quietly, status 0.
#[test]
fn a_closed_pipe_ends_a_command_quietly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = imported(&sandbox, &repo, "run_1");
    let next = Transcript::new("my-agent", "run_2")
        .prompt("Hello")
        .save(&sandbox.path("next.jsonl"));
    for args in [
        &["status"][..],
        &["status", "--json"],
        &["doctor"],
        &["doctor", "--json"],
        &["--help"],
        &["--version"],
        &["import", &file],
        &["redact", "--check", &file],
        &["init"],
        &["import", &next, "--json"],
    ] {
        let run = Started::with_closed_stdout(repo.env.register_command(&repo.dir, args)).wait();
        assert_eq!(
            (run.status, run.err().as_str()),
            (Some(0), ""),
            "{}",
            run.describe()
        );
    }
    // What the command was asked for was done all the same.
    assert_eq!(repo.store().snapshots("my-agent:run_2").len(), 1);
}

// --------------------------------------------------------------------------------------------------- status and doctor

// REQ-QUERY-009: a person would not see on one screen what is recorded and what waits.
#[test]
fn status_says_what_is_recorded() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    // Without a store: it says so, and that is a true answer.
    let run = repo.register_watched(&["status"]);
    run.ok().says("git").says("init");
    assert_eq!(repo.recorded_sessions(), 0);
    // With an empty store.
    repo.register(&["init"]).ok();
    repo.register_watched(&["status"]).ok();
    assert_eq!(repo.recorded_sessions(), 0);
    // After imports.
    for n in 1..=3 {
        imported(&sandbox, &repo, &format!("run_{n}"));
    }
    let run = repo.register_watched(&["status"]);
    run.ok().says("3 sessions");
    assert!(
        run.out().lines().count() <= 24,
        "more than one screen\n{}",
        run.describe()
    );
    assert_eq!(repo.recorded_sessions(), 3);
}

// REQ-QUERY-009: a failure of the last import, or a register that uses much disk, would not be seen.
#[test]
fn status_names_what_the_requirement_lists() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    imported(&sandbox, &repo, "run_1");
    let out = repo.register(&["status"]).ok().out().to_lowercase();
    // Is capture on, which agents are hooked, what waits, what failed last, how many sessions and links, the disk.
    for word in [
        "capture", "agent", "waiting", "fail", "session", "link", "disk",
    ] {
        assert!(
            out.contains(word),
            "status does not speak of {word:?}:\n{out}"
        );
    }
}

// REQ-QUERY-009, REQ-LINK-004, REQ-LINK-009: `status` would count one link twice because it was observed twice, or count a
// link that was withdrawn. The records are written with plain Git, as another clone would have made them.
#[test]
fn status_counts_linked_and_withdrawn_pairs() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let session = "my-agent:run_1";
    let (first, second) = (repo.git(&["rev-parse", "HEAD~1"]), repo.head());
    let third = repo.commit("Third commit");
    let agent = r#""kind":"agent","evidence":["env:my-agent"]"#;
    let void = |commit: &str| void_record(commit, session, 1_766_430_100);
    let void_id = |commit: &str| void(commit).0.rsplit('/').next().unwrap().to_string();
    repo.store().add_records(&[
        // Observed twice: one pair.
        link_record(&first, session, 1_766_430_000, agent),
        link_record(
            &first,
            session,
            1_766_430_001,
            r#""kind":"agent","evidence":["files:2","tool-commit"]"#,
        ),
        // Withdrawn.
        link_record(&second, session, 1_766_430_000, agent),
        void(&second),
        // Withdrawn, and linked again by a person.
        link_record(&third, session, 1_766_430_000, agent),
        void(&third),
        link_record(
            &third,
            session,
            1_766_430_200,
            &format!(
                r#""kind":"manual","evidence":[],"after":["{}"]"#,
                void_id(&third)
            ),
        ),
    ]);
    repo.store().assert_sound();
    let run = repo.register_watched(&["status", "--json"]);
    let recorded = run.ok().json().at("recorded").clone();
    assert_eq!(
        (
            recorded.at("links").number(),
            recorded.at("withdrawn").number()
        ),
        (2, 1),
        "{}",
        run.describe()
    );
    repo.register_watched(&["status"])
        .ok()
        .says("2 links")
        .says("1 withdrawn");
}

// REQ-QUERY-009: `status` would take a minute on a large register, or claim numbers that it did not count. ARCHITECTURE
// §7.5: over 10,000 records it says "counted by name", and what the names say.
#[test]
fn status_counts_a_large_ledger_by_name() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    imported(&sandbox, &repo, "run_1");
    // One session is recorded, and 9,999 voids make 10,000 records: still counted exactly.
    let records: Vec<_> = (0..10_000u32)
        .map(|n| {
            void_record(
                &sha256::hex(&n.to_le_bytes())[..40],
                "my-agent:run_1",
                1_766_430_000,
            )
        })
        .collect();
    repo.store().add_records(&records[..9_999]);
    let run = repo.register_watched(&["status"]);
    run.ok().hides("counted by name");
    assert_eq!(repo.recorded_sessions(), 1);
    repo.store().add_records(&records[9_999..]);
    let run = repo.register_watched(&["status"]);
    run.ok().says("counted by name");
    assert!(
        run.out()
            .replace([',', ' ', '\u{202f}'], "")
            .contains("10000"),
        "{}",
        run.describe()
    );
    let json = repo.register(&["status", "--json"]).ok().json();
    let shown = format!("{json:?}");
    assert!(
        shown.contains(r#"("countedByName", Bool(true))"#),
        "{shown}"
    );
}

// REQ-QUERY-009, REQ-NFR-009: a damaged register would be shown as an empty one. ARCHITECTURE §7.5: status 2, what is damaged
// is said, and numbers that cannot be known are absent and not zero.
#[test]
fn status_of_a_damaged_store_does_not_say_zero() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    imported(&sandbox, &repo, "run_1");
    let store = repo.store();
    // The ledger's ref names a commit that is not there.
    let path = store.path.join("refs/register/ledger");
    assert!(path.is_file(), "the ledger is a loose ref");
    std::fs::write(&path, format!("{}\n", "1".repeat(40))).unwrap();
    let run = repo.register_watched(&["status"]);
    run.status(2).says("ledger");
    let run = repo.register_watched(&["status", "--json"]);
    let json = run.status(2).json();
    assert!(!json.at("error").text().is_empty(), "{}", run.describe());
    let sessions = json
        .get("recorded")
        .and_then(|recorded| recorded.get("sessions"));
    assert!(
        matches!(sessions, None | Some(Json::Null)),
        "{}",
        run.describe()
    );
}

// REQ-INST-003: `doctor` would leave a person with a problem and no fix.
#[test]
fn doctor_prints_a_line_for_each_check_and_a_fix_for_each_failure() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let with_store = |repo: &Repo| {
        let text = repo.register_watched(&["doctor"]);
        let json = repo.register_watched(&["doctor", "--json"]);
        assert_eq!(text.status, json.status);
        let document = json.json();
        for check in document.at("checks").items() {
            let (name, result) = (check.at("check").text(), check.at("result").text());
            let has_line = text
                .out()
                .lines()
                .any(|line| line.contains(name) && line.contains(result));
            assert!(has_line, "no line for {name}\n{}", text.describe());
            if result == "fail" || result == "warn" {
                assert!(
                    text.out().contains(check.at("fix").text()),
                    "no fix for {name}\n{}",
                    text.describe()
                );
            }
        }
        (text.status, document)
    };
    let (status, document) = with_store(&repo);
    assert_eq!(status, Some(0), "no store yet is no failure: {document:?}");
    repo.register(&["init"]).ok();
    assert_eq!(with_store(&repo).0, Some(0));
    imported(&sandbox, &repo, "run_1");
    let (status, document) = with_store(&repo);
    assert_eq!(status, Some(0));
    // `git register` works here, because the sandbox has the link.
    assert_eq!(check(&document, "binary").at("result").text(), "ok");

    // A damaged ledger is a failure with a fix.
    std::fs::write(
        repo.store().path.join("refs/register/ledger"),
        format!("{}\n", "1".repeat(40)),
    )
    .unwrap();
    let (status, document) = with_store(&repo);
    assert_eq!(status, Some(1), "{document:?}");
    assert!(
        document
            .at("checks")
            .items()
            .iter()
            .any(|check| check.at("result").text() == "fail")
    );
}

// REQ-INST-003, REQ-INST-005: on a machine without Git, or with one that is too old, the message would be about something
// else. ARCHITECTURE §7.5: a failed check of `doctor` with status 1, and status 2 for the others.
#[test]
fn git_that_is_missing_or_too_old() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = imported(&sandbox, &repo, "run_1");
    let before = repo.store().picture();
    let empty = sandbox.path("no-programs");
    std::fs::create_dir_all(&empty).unwrap();
    let old = sandbox.path("old-programs");
    put_program(&old.join("git"), "#!/bin/sh\necho 'git version 2.33.8'\n");
    for (dir, version) in [(&empty, None), (&old, Some("2.33"))] {
        let run = |args: &[&str]| {
            repo.env
                .register_with(&repo.dir, args, &[("PATH", text(dir))])
        };
        let doctor = run(&["doctor"]);
        doctor.status(1).says("Git").says(version.unwrap_or("Git"));
        let document = run(&["doctor", "--json"]).status(1).json();
        assert_eq!(check(&document, "git").at("result").text(), "fail");
        assert!(!check(&document, "git").at("fix").text().is_empty());
        for args in [&["status"][..], &["init"], &["import", &file]] {
            let run = run(args);
            run.refused(2).says("Git");
            assert_eq!(
                run.err().trim_end().lines().count(),
                1,
                "one line that says so\n{}",
                run.describe()
            );
            if let Some(version) = version {
                run.says(version);
            }
        }
    }
    before.assert_same(&repo.store().picture());
}

// REQ-INST-003: `doctor` would end with "fine" although it was asked something else.
#[test]
fn doctor_refuses_wrong_arguments_with_status_2() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.register_watched(&["doctor", "--bogus"]).refused(2);
    repo.register_watched(&["doctor", "extra"]).refused(2);
}

// REQ-NFR-008, REQ-INST-003: a check that only looks would create the file it looks for, outside the repository
// (ARCHITECTURE §7.2).
#[cfg(unix)]
#[test]
fn a_check_does_not_follow_or_make_the_lock() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let target = sandbox.path("outside-lock");
    let lock = repo.register_dir().join("lock");
    if lock.exists() {
        std::fs::remove_file(&lock).unwrap();
    }
    std::os::unix::fs::symlink(&target, &lock).unwrap();
    for args in [&["doctor"][..], &["status"]] {
        repo.register(args).assert_no_panic();
        assert!(
            !target.exists(),
            "{args:?} made the file that the link names"
        );
    }
}

// ------------------------------------------------------------------------------------------------------ init and -C

// REQ-INST-005: a second `init` would fail, or make the register anew and lose what is recorded.
#[test]
fn init_twice_keeps_what_is_recorded() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        let repo = sandbox.repo_with(format.name(), format);
        repo.register_watched(&["init"])
            .ok()
            .says(text(&repo.store().path))
            .says(format.name());
        imported(&sandbox, &repo, "run_1");
        let before = repo.store().picture();
        repo.register_watched(&["init"]).ok();
        before.assert_same(&repo.store().picture());
    }
}

// REQ-INST-005: `-C <dir>`, which every command's help names, would act on another repository.
#[test]
fn a_directory_can_be_given() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("some where");
    let home = sandbox.path("home");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&repo.dir.join("t.jsonl"));
    assert!(file.ends_with("t.jsonl"));
    let run = |args: &[&str]| sandbox.env.register(&home, args);
    run(&["-C", text(&repo.dir), "init"]).ok();
    // A path is meant from that directory, as with `git -C`.
    run(&["-C", text(&repo.dir), "import", "t.jsonl"]).ok();
    assert_eq!(repo.recorded_sessions(), 1);
    run(&["-C", "missing", "status"]).refused(2);
    // REQ-NFR-006: a person can have typed any argument there, also a URL with a login.
    let url = "https://ada:hunter2pw@host.test/x";
    let refused = run(&["-C", url, "status"]);
    refused.refused(2).says("\"https://host.test/x\"");
    refused.hides("ada").hides("hunter2pw");
    // Git's own option in front of the second name.
    let mut command = sandbox.env.command("git", &home);
    command.args(["-C", text(&repo.dir), "register", "status"]);
    Started::new(command, b"").wait().ok().says("1 session");
}

// REQ-INST-005, REQ-NFR-006: a disk that cannot be written would give no reason, or a session that is only half there.
#[cfg(unix)]
#[test]
fn a_register_that_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    let dir = repo.register_dir();
    let objects = repo.store().path.join("objects");
    let set = |mode: u32| {
        for path in [&objects, &repo.store().path, &dir] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    set(0o500);
    let run = repo.register(&["import", &file]);
    // Before anything is checked, so that the sandbox can be removed.
    set(0o700);
    run.refused(2);
    assert!(repo.store().ledger().is_empty());
    repo.register(&["import", &file]).ok();
    repo.store().assert_sound();
}
