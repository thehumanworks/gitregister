//! `log`, and the sessions that a message names in `show`: REQ-QUERY-002 and REQ-LINEAGE-002 (ARCHITECTURE §5.7,
//! DECISIONS D52 and D54).
//!
//! Git processes are counted, held up and made to happen at one moment by a stand-in for `git` that is first on the path
//! of the sandbox: it writes down its arguments, does what the test says, and then becomes the real one.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use e2e::json::quote;
use e2e::transport::{script, with_each_git};
use e2e::{Format, Repo, Sandbox, Started, Transcript, link_record, session_id, text};

const RUN_1: &str = "my-agent:run_1";
const RUN_7: &str = "my-agent:run_7";
const CODEX: &str = "codex:s-2";
const CLAUDE: &str = "claude-code:s-3";
const EVIDENCE: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
const AT: u64 = 1_766_440_000;
/// `AT` as the documents have it.
const AT_WORDS: &str = "2025-12-22T21:46:40Z";

const NAMED_NOTE: &str = "~ and a number: so many sessions are named in the message, not recorded. 'gitregister show <commit>' lists them.\n";

const LACKS: &str =
    "This clone lacks a commit of the range: a missing commit and those behind it are not shown.\n";

fn trailer(sessions: &[&str]) -> String {
    let lines = sessions.iter().map(|one| format!("Agent-Session: {one}\n"));
    lines.collect()
}

/// A line of the text form.
fn line(id: &str, column: &str, subject: &str) -> String {
    format!("{}  {column:22}  {subject}\n", &id[..12])
}

/// A session that is linked and was never captured, as a document has it.
fn linked(key: &str) -> String {
    let kind = key.split(':').next().unwrap();
    format!(
        r#"{{"key":"{key}","id":"{}","provider":{{"kind":"{kind}"}},"transcript":{{"state":"never captured","otherSnapshots":[],"scrubbedSnapshots":[]}},"diverged":false,"mayBeIncomplete":false,"links":[{{"kind":"agent","evidence":["env:{kind}"],"at":"{AT_WORDS}","observations":1}}],"withdrawn":false,"withdrawals":[]}}"#,
        session_id(key)
    )
}

fn named(key: &str, has_entry: bool) -> String {
    format!(
        r#"{{"key":"{key}","id":"{}","hasEntry":{has_entry}}}"#,
        session_id(key)
    )
}

/// A commit, as a document has it.
fn commit(id: &str, subject: &str, sessions: &[String], named: &[String]) -> String {
    format!(
        r#"{{"id":"{id}","subject":{},"isHere":true,"sessions":[{}],"named":[{}],"mayBeIncomplete":false}}"#,
        quote(subject),
        sessions.join(","),
        named.join(",")
    )
}

fn document(commits: &[String], has_more: bool) -> String {
    format!(
        "{{\"commits\":[{}],\"rangeIsCut\":false,\"mayBeIncomplete\":false,\"hasMore\":{has_more},\"queueNotRead\":false}}\n",
        commits.join(",")
    )
}

/// The Git on the path, or the one that is given.
fn real_git(given: Option<&Path>) -> PathBuf {
    let on_path = || {
        let path = std::env::var_os("PATH").expect("the caller has a PATH");
        let mut found = std::env::split_paths(&path).map(|dir| dir.join("git"));
        found.find(|git| git.is_file()).expect("Git is on PATH")
    };
    given.map_or_else(on_path, Path::to_path_buf)
}

/// Puts the stand-in in front of Git. `first` is what it does before it becomes Git, where `$real` is the real one. What
/// it wrote down is in the file that is returned.
fn stand_in(sandbox: &Sandbox, git: Option<&Path>, first: &str) -> PathBuf {
    let trace = sandbox.path("trace");
    let git = real_git(git);
    let body = format!(
        "real='{}'\necho \"$*\" >>'{}'\n{first}\nexec \"$real\" \"$@\"\n",
        text(&git),
        text(&trace)
    );
    script(&sandbox.env.bin().join("git"), &body);
    trace
}

/// The command lines in a trace with these words.
fn traced(trace: &Path, words: &str) -> Vec<String> {
    let trace = std::fs::read_to_string(trace).unwrap();
    let lines = trace.lines().filter(|line| line.contains(words));
    lines.map(str::to_string).collect()
}

/// Commits on `main` that change nothing, the first of them on top of what is there.
fn add_commits(repo: &Repo, count: usize, message: impl Fn(usize) -> String) {
    let mut stream = String::new();
    let from = repo.git_run(&["rev-parse", "-q", "--verify", "main"]);
    for number in 1..=count {
        let message = message(number);
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter A <a@example.com> {} +0000\ndata {}\n{message}\n",
            1_766_500_000 + number,
            message.len()
        ));
        if number == 1 && from.status == Some(0) {
            stream.push_str(&format!("from {}", from.out()));
        }
        stream.push('\n');
    }
    let args = ["fast-import", "--quiet"];
    let done = repo.env.git_at(&repo.dir, AT, &args, stream.as_bytes());
    assert_eq!(done.status, Some(0), "{}", done.describe());
}

/// A repository with a register and a history of this length.
fn long_history(sandbox: &Sandbox, count: usize) -> Repo {
    let repo = sandbox.empty_repo("code", Format::Sha1);
    add_commits(&repo, count, |number| format!("Commit {number}"));
    repo.register(&["init"]).ok();
    repo
}

// REQ-QUERY-002, REQ-QUERY-006, REQ-LINEAGE-002: a user would not find which commits an agent made, or read a session that a
// message names as one that is recorded.
#[test]
fn the_log_of_a_history() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        let repo = sandbox.repo_with(format.name(), format);
        let first = repo.git(&["rev-parse", "HEAD~1"]);
        let second = repo.head();
        let agent = repo.commit("Add the parser");
        let port = repo.commit(&format!("Port it\n\nWhy\n\n{}", trailer(&[CODEX, RUN_7])));
        let both = repo.commit(&format!("Both\n\n{}", trailer(&[RUN_1, CLAUDE])));
        let tidy = repo.commit("Tidy");
        repo.register(&["init"]).ok();
        let file = Transcript::new("my-agent", "run_7").prompt("Port it");
        let file = file.save(&sandbox.path("t.jsonl"));
        repo.register(&["import", &file]).ok();
        repo.store().add_records(&[
            link_record(&agent, RUN_1, AT, EVIDENCE),
            link_record(&both, RUN_1, AT, EVIDENCE),
            link_record(
                &both,
                "codex:s-9",
                AT,
                &EVIDENCE.replace("my-agent", "codex"),
            ),
        ]);

        let lines = [
            line(&tidy, "-", "Tidy"),
            line(&both, "2 codex, my-agent ~1", "Both"),
            line(&port, "~2", "Port it"),
            line(&agent, "1 my-agent", "Add the parser"),
            line(&second, "-", "Second commit"),
            line(&first, "-", "First commit"),
        ];
        let documents = [
            commit(&tidy, "Tidy", &[], &[]),
            commit(
                &both,
                "Both",
                &[linked("codex:s-9"), linked(RUN_1)],
                &[named(CLAUDE, false)],
            ),
            commit(
                &port,
                "Port it",
                &[],
                &[named(CODEX, false), named(RUN_7, true)],
            ),
            commit(&agent, "Add the parser", &[linked(RUN_1)], &[]),
            commit(&second, "Second commit", &[], &[]),
            commit(&first, "First commit", &[], &[]),
        ];
        let range = format!("{second}..HEAD~1");
        let merge = format!("{agent}...HEAD~1");
        let cases: [(&[&str], &[usize], bool); 15] = [
            (&[], &[0, 1, 2, 3, 4, 5], false),
            (&["HEAD"], &[0, 1, 2, 3, 4, 5], false),
            (&["-n", "2"], &[0, 1], true),
            (&["--max-count=6"], &[0, 1, 2, 3, 4, 5], false),
            (&["-n", "0"], &[], true),
            (&["--agent-only"], &[1, 2, 3], false),
            (&["--no-agent"], &[0, 4, 5], false),
            // The count is that of the commits that the filter keeps.
            (&["--agent-only", "-n", "2"], &[1, 2], true),
            (&["--agent-only", "-n", "3"], &[1, 2, 3], false),
            (&["--no-agent", "-n", "2"], &[0, 4], true),
            (&[&range], &[1, 2, 3], false),
            (&[&range, "--no-agent"], &[], false),
            (&["-n", "1", &range], &[1], true),
            (&[&merge], &[1, 2], false),
            (&["HEAD..HEAD"], &[], false),
        ];
        for (args, expected, has_more) in cases {
            let args = [&["log"], args].concat();
            let mut out: String = expected.iter().map(|at| lines[*at].as_str()).collect();
            if out.contains('~') {
                out.push('\n');
                out.push_str(NAMED_NOTE);
            }
            let run = repo.register(&args);
            run.ok();
            assert_eq!((run.out(), run.err()), (out, String::new()), "{args:?}");
            let run = repo.register(&[&args[..], &["--json"]].concat());
            run.ok();
            let commits: Vec<String> = expected.iter().map(|at| documents[*at].clone()).collect();
            assert_eq!(run.out(), document(&commits, has_more), "{args:?}");
        }

        // `show` has the same commits, and says what to do about the sessions that are only named.
        let short = |id: &str| id[..12].to_string();
        let run = repo.register(&["show", &tidy, &port]);
        let expected = format!(
            "{0}  Tidy\n  no sessions linked\n  'gitregister resolve {tidy}' looks for commits with an equal patch\n\n{1}  Port it\n  no sessions linked\n  {CODEX}  named in the message, not recorded\n  {RUN_7}  named in the message, not recorded\n    'gitregister resolve {port} --write' records them\n",
            short(&tidy),
            short(&port)
        );
        assert_eq!(run.ok().out(), expected);
        let run = repo.register(&["show", &both]);
        let ends = format!(
            "  {CLAUDE}  named in the message, not recorded\n    'gitregister resolve {both} --write' records it\n"
        );
        assert!(run.ok().out().ends_with(&ends), "{}", run.describe());
        run.hides("no sessions linked").hides("looks for commits");
        let run = repo.register(&["show", "--json", &tidy, &both, &port]);
        assert_eq!(
            run.ok().out(),
            document(&documents[..3], false).replace("\"hasMore\":false,", "")
        );
    }
}

// REQ-LINEAGE-002, REQ-LINK-009: a user who cherry-picked an agent's commit would see nothing of its session, or read what
// the message says as if it were recorded.
#[test]
fn a_cherry_picked_commit_names_its_session() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.git(&["checkout", "-q", "-b", "side"]);
    let original = repo.commit(&format!("Fix it\n\n{}", trailer(&[RUN_1])));
    repo.store()
        .add_records(&[link_record(&original, RUN_1, AT, EVIDENCE)]);
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&[
        "-c",
        "core.hooksPath=/dev/null",
        "cherry-pick",
        "--allow-empty",
        &original,
    ]);
    let copy = repo.head();
    assert_ne!(copy, original);

    let first_line = |args: &[&str]| {
        let run = repo.register(args);
        run.ok().out().lines().next().unwrap().to_string() + "\n"
    };
    assert_eq!(
        first_line(&["log", "side"]),
        line(&original, "1 my-agent", "Fix it")
    );
    assert_eq!(first_line(&["log"]), line(&copy, "~1", "Fix it"));
    let shown = repo.register(&["show", "HEAD", "--json"]).ok().json();
    let of_copy = shown.at("commits.0");
    assert!(of_copy.at("sessions").items().is_empty(), "it is no link");
    assert_eq!(of_copy.at("named").items().len(), 1);
    assert_eq!(of_copy.at("named.0.key").text(), RUN_1);
    repo.register(&["show", "HEAD"])
        .ok()
        .says("  no sessions linked\n")
        .says(&format!(
            "  {RUN_1}  named in the message, not recorded\n    'gitregister resolve {copy} --write' records it\n"
        ));

    // The user says that it has nothing to do with this commit.
    repo.register(&["unlink", "HEAD", RUN_1]).ok();
    for args in [&["show", "HEAD"][..], &["log", "-n", "1"]] {
        repo.register(args)
            .ok()
            .hides(RUN_1)
            .hides("named")
            .hides("~");
        let json = repo.register(&[args, &["--json"]].concat()).ok().json();
        assert!(json.at("commits.0.named").items().is_empty());
        assert!(json.at("commits.0.sessions").items().is_empty());
    }
    let agent_only = repo.register(&["log", "--agent-only"]);
    assert_eq!(agent_only.ok().out(), "");
}

// REQ-QUERY-002, DECISIONS D54: `log | head` on a long history would read all of it, or end with an error. The stand-in holds
// the second walk until `head` has gone, so that the test does not depend on who is faster.
#[test]
fn a_reader_that_has_seen_enough_ends_the_log() {
    let sandbox = Sandbox::new();
    let repo = long_history(&sandbox, 3_000);
    let gone = sandbox.path("gone");
    let hold = format!(
        "case \"$*\" in *--skip=1000*) while [ ! -e '{}' ]; do sleep 0.05; done;; esac",
        text(&gone)
    );
    let trace = stand_in(&sandbox, None, &hold);
    for json in ["", " --json"] {
        let _ = std::fs::remove_file(&gone);
        std::fs::write(&trace, "").unwrap();
        // `head` has to be the only one that has the reading end.
        let pipeline = format!(
            "{{ '{}' log{json}; echo $? >'{}'; }} | {{ head -c 13; exec 0<&-; : >'{}'; }}",
            text(&e2e::binary()),
            text(&sandbox.path("status")),
            text(&gone)
        );
        let start = Instant::now();
        let mut command = repo.env.command("/bin/sh", &repo.dir);
        command.args(["-c", &pipeline]);
        let run = Started::new(command, b"").wait();
        assert!(start.elapsed() < Duration::from_secs(60), "it took long");
        assert_eq!((run.out().len(), run.err()), (13, String::new()));
        let status = std::fs::read_to_string(sandbox.path("status")).unwrap();
        assert_eq!(status, "0\n");
        // At most two pieces were listed: one, when the first is more than a pipe takes. The third thousand of commits was
        // never read.
        for words in ["--skip=", "--no-walk=unsorted"] {
            let count = traced(&trace, words).len();
            assert!((1..=2).contains(&count), "{words} {count}");
        }
    }

    // The same without anybody who reads.
    let _ = std::fs::write(&trace, "");
    let command = repo.env.register_command(&repo.dir, &["log"]);
    let run = Started::with_closed_stdout(command).wait();
    assert_eq!((run.status, run.err()), (Some(0), String::new()));
    assert_eq!(traced(&trace, "--no-walk=unsorted").len(), 1);
}

// REQ-NFR-008: a subject would move the cursor of the terminal, or its end would be missing without a word.
#[test]
fn a_subject_is_escaped_and_whole() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let long = "word ".repeat(800) + "end";
    let evil = "Red \u{1b}[31m\u{202e}tab\there";
    let ids = [repo.commit(&long), repo.commit(evil)];
    let shown = [&long, "Red \\u{1b}[31m\\u{202e}tab\\u{9}here"];
    let expected = line(&ids[1], "-", shown[1]) + &line(&ids[0], "-", shown[0]);
    let log = repo.register(&["log", "HEAD~2.."]);
    log.ok().is_safe_for_a_terminal();
    assert_eq!(log.out(), expected);
    for (id, subject) in ids.iter().zip(shown) {
        let show = repo.register(&["show", id]);
        show.ok().is_safe_for_a_terminal();
        let first = format!("{}  {subject}\n", &id[..12]);
        assert!(show.out().starts_with(&first), "{}", show.describe());
    }
    let json = repo.register(&["log", "HEAD~2..", "--json"]);
    json.ok().is_safe_for_a_terminal();
    assert_eq!(json.json().at("commits.0.subject").text(), evil);
    assert_eq!(json.json().at("commits.1.subject").text(), long);
}

// REQ-QUERY-002, DECISIONS D54: a commit would be missing or be there twice when somebody commits, resets or fetches while
// the log is written. The stand-in moves the ref when it sees the second walk.
#[test]
fn a_ref_that_moves_changes_nothing() {
    let sandbox = Sandbox::new();
    let repo = long_history(&sandbox, 2_500);
    repo.git(&["branch", "left", "main~2200"]);
    let tree = repo.git(&["rev-parse", "main^{tree}"]);
    let new = repo.git(&["commit-tree", "-p", "main", "-m", "New", &tree]);
    let start = |name: &str| repo.git(&["rev-parse", name]);
    let cases = [
        (&["log"][..], "main", new),
        (&["log"], "main", start("main~1")),
        (&["log", "left..main"], "left", start("main~100")),
        (&["log", "left..main"], "main", start("main~1700")),
        (&["log", "left...main", "--no-agent"], "left", start("main")),
    ];
    for (args, branch, to) in cases {
        for json in [&[][..], &["--json"]] {
            let args = [args, json].concat();
            let before = start(branch);
            let whole = repo.register(&args);
            whole.ok();
            let expected = if args.contains(&"left..main") || args.contains(&"left...main") {
                2_200
            } else {
                2_500
            };
            assert_eq!(whole.out().matches("Commit ").count(), expected);

            // Without the variables with which the program calls Git.
            let moves = format!(
                "case \"$*\" in *--skip=1000*) env -i \"$real\" --git-dir='{}' update-ref refs/heads/{branch} {to};; esac",
                text(&repo.git_dir())
            );
            let trace = stand_in(&sandbox, None, &moves);
            let run = repo.register(&args);
            run.ok();
            std::fs::remove_file(sandbox.env.bin().join("git")).unwrap();
            assert_eq!(start(branch), to, "the branch was moved");
            assert_eq!(traced(&trace, "--skip=").len(), 2);
            std::fs::remove_file(trace).unwrap();
            assert!(run.out() == whole.out(), "{args:?} {branch} changed");
            repo.git(&["update-ref", &format!("refs/heads/{branch}"), &before]);
        }
    }
}

// REQ-QUERY-002, REQ-NFR-005, DECISIONS D54: the log of a long history would take the square of its length, because every
// piece walks from the start.
#[test]
fn a_long_history_takes_few_walks() {
    let sandbox = Sandbox::new();
    let repo = long_history(&sandbox, 9_000);
    let trace = stand_in(&sandbox, None, "");
    let run = repo.register(&["log"]);
    let out = run.ok().out();
    let subjects = out.lines().map(|line| line.rsplit(' ').next().unwrap());
    let numbers: Vec<usize> = subjects.map(|number| number.parse().unwrap()).collect();
    assert!(numbers.into_iter().eq((1..=9_000).rev()), "each once");
    let walks = || {
        let mut walks = traced(&trace, "rev-list");
        walks.retain(|line| !line.contains("--no-walk"));
        walks
    };
    let of_all = walks();
    assert!(of_all.len() <= 5, "{of_all:#?}");
    assert_eq!(traced(&trace, "--no-walk=unsorted").len(), 9);

    // A small number says nothing of how far the walk goes when a filter leaves commits out.
    let run = repo.register(&["log", "--agent-only", "-n", "1"]);
    assert_eq!(run.ok().out(), "");
    let of_kept = walks().split_off(of_all.len());
    assert!((1..=5).contains(&of_kept.len()), "{of_kept:#?}");
}

/// What a person sees of the repository through ordinary Git commands.
fn seen_by_git(repo: &Repo) -> String {
    [
        vec!["log", "--all", "--format=%H %D %s"],
        vec!["for-each-ref"],
        vec!["count-objects", "-v"],
        vec!["config", "--local", "--list"],
        vec!["status", "--porcelain"],
    ]
    .iter()
    .map(|args| format!("$ git {}\n{}\n", args.join(" "), repo.git(args)))
    .collect()
}

// REQ-STORE-001, REQ-STORE-004: ARCHITECTURE §9.1, "Footprint". A user would find something changed after a look at the log.
#[test]
fn the_log_leaves_the_repository_as_it_is() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        let repo = sandbox.repo_with(format.name(), format);
        repo.commit(&format!("Fix it\n\n{}", trailer(&[RUN_1])));
        repo.make_messy();
        // Without a register it says so and makes none.
        repo.register_watched(&["log"]).refused(2);
        assert!(!repo.register_dir().exists());
        repo.register_watched(&["init"]).ok();
        repo.register(&["link", "HEAD~1", CODEX]).ok();
        let (code, store) = (seen_by_git(&repo), repo.store().picture());
        for args in [
            &["log"][..],
            &["log", "--json"],
            &["log", "--agent-only", "-n", "1"],
            &["log", "HEAD~1.."],
            &["show", "HEAD"],
            &["show", "HEAD~2..", "--json"],
        ] {
            repo.register_watched(args).ok();
        }
        repo.register_watched(&["log", "nope"]).refused(2);
        assert_eq!(seen_by_git(&repo), code, "{}", format.name());
        store.assert_same(&repo.store().picture());
    }
}

/// Removes the object of a commit, which has to be a file of its own.
fn lose(repo: &Repo, commit: &str) {
    let file = repo.git_dir().join("objects").join(&commit[..2]);
    std::fs::remove_file(file.join(&commit[2..])).unwrap();
}

// REQ-NFR-009, ARCHITECTURE §5.7 and §7.3: a commit that this clone lacks would end the command without a word on the others,
// or be asked of the remote.
#[test]
fn the_log_ends_before_a_commit_that_is_not_here() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let source = sandbox.repo("source");
        for number in 1..=5 {
            source.commit(&format!("Commit {number}"));
        }
        for (has_graph, is_partial) in [(false, false), (true, false), (true, true), (false, true)]
        {
            let name = format!("code-{has_graph}-{is_partial}");
            let options: &[&str] = match is_partial {
                true => &["--no-checkout", "--filter=blob:none"],
                false => &["--no-checkout"],
            };
            let repo = sandbox.clone_of(&source, &name, options);
            // Each object in a file of its own.
            let packs = repo.git_dir().join("objects/pack");
            let away = sandbox.path(&format!("{name}-packs"));
            std::fs::rename(&packs, &away).unwrap();
            for pack in std::fs::read_dir(&away).unwrap() {
                let pack = pack.unwrap().path();
                if pack.extension().is_some_and(|end| end == "pack") {
                    let bytes = std::fs::read(&pack).unwrap();
                    let args = ["unpack-objects", "-q"];
                    repo.env.git_at(&repo.dir, AT, &args, &bytes).ok();
                }
            }
            if has_graph {
                repo.git(&["commit-graph", "write", "--reachable"]);
            }
            repo.register(&["init"]).ok();
            let ids = repo.git(&["rev-list", "main"]);
            let ids: Vec<&str> = ids.lines().collect();
            lose(&repo, ids[3]);
            // An old Git that finds the way in the objects cannot go on past one that is not there.
            let can_list = git.is_none() || has_graph;

            let lines: String = (0..3)
                .map(|at| line(ids[at], "-", &format!("Commit {}", 5 - at)))
                .collect();
            let note = format!("\n{LACKS}");
            for args in [&["log"][..], &["log", "HEAD"]] {
                let run = repo.register(args);
                let json = repo.register(&[args, &["--json"]].concat());
                if can_list {
                    assert_eq!(run.ok().out(), format!("{lines}{note}"), "{name}");
                    let json = json.ok().json();
                    assert_eq!(json.at("commits").items().len(), 3);
                    assert_eq!(json.at("rangeIsCut").canonical(), "true");
                    assert_eq!(json.at("hasMore").canonical(), "false");
                } else {
                    run.refused(2).says("`git rev-list` failed");
                    json.status(2).says("\"error\":");
                }
            }
            // What is asked for is here.
            for args in [&["log", "HEAD~2.."][..], &["log", "-n", "2"]] {
                let expected: String = lines.split_inclusive('\n').take(2).collect();
                assert_eq!(repo.register(args).ok().out(), expected, "{name} {args:?}");
            }
            if can_list {
                let range = format!("{}..HEAD", ids[5]);
                let run = repo.register(&["show", &range]);
                assert!(run.ok().out().ends_with(&note), "{}", run.describe());
                let json = repo.register(&["show", &range, "--json"]).ok().json();
                assert_eq!(json.at("commits").items().len(), 3);
                assert_eq!(json.at("rangeIsCut").canonical(), "true");
            }
            // The remote is there and has it.
            for args in [
                &["log", ids[3]][..],
                &["log", "HEAD~3"],
                &["show", "HEAD~3"],
            ] {
                repo.register(args).refused(2);
            }
            let object = repo.git_dir().join("objects").join(&ids[3][..2]);
            assert!(!object.join(&ids[3][2..]).exists(), "it was fetched");
            let packs = std::fs::read_dir(&packs).map(|dir| dir.count());
            assert_eq!(packs.unwrap_or(0), 0, "something was fetched");
        }
    });
}

// REQ-NFR-009, REQ-QUERY-002, ARCHITECTURE §5.7: a merge of which one side lacks a commit. The commits of the other side would
// be missing without a word, or those behind the missing one listed as if the history had no hole.
#[test]
fn the_log_goes_on_along_the_other_side_of_a_merge() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let base = repo.commit("Base");
        repo.git(&["checkout", "-q", "-b", "side"]);
        let behind = repo.commit("Side 1");
        let missing = repo.commit("Side 2");
        repo.commit("Side 3");
        repo.git(&["checkout", "-q", "main"]);
        repo.commit("Main 1");
        repo.commit("Main 2");
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
        repo.commit("Top");
        // An object of its own that leads to the commit.
        repo.git(&["tag", "-a", "-m", "One", "one"]);
        repo.register(&["init"]).ok();
        let of_base = format!("{base}..HEAD");
        let all = |range: &str| {
            let ids = repo.git(&["rev-list", range]);
            let mut ids: Vec<String> = ids.lines().map(str::to_string).collect();
            ids.retain(|id| *id != missing && *id != behind);
            ids
        };
        let expected = [all("HEAD"), all(&of_base)];
        assert_eq!(expected[1].len(), 5);
        // The commit is found missing before the walk is over.
        assert_ne!(expected[0].last(), expected[1].last());

        for has_graph in [false, true] {
            if has_graph {
                repo.git(&["commit-graph", "write", "--reachable"]);
            }
            let file = repo.git_dir().join("objects").join(&missing[..2]);
            let file = file.join(&missing[2..]);
            let away = sandbox.path("away");
            std::fs::rename(&file, &away).unwrap();
            for (args, expected) in [
                (&["log"][..], &expected[0]),
                (&["log", "one"], &expected[0]),
                (&["log", &of_base], &expected[1]),
                (&["show", &of_base], &expected[1]),
            ] {
                let text = repo.register(args);
                let json = repo.register(&[args, &["--json"]].concat());
                if git.is_some() && !has_graph {
                    text.refused(2).says("`git rev-list` failed");
                    json.status(2).says("\"error\":");
                    continue;
                }
                let what = format!("{has_graph} {args:?}");
                assert!(text.ok().out().ends_with(&format!("\n\n{LACKS}")), "{what}");
                let json = json.ok().json();
                let ids = json.at("commits").items().iter();
                let ids: Vec<&str> = ids.map(|one| one.at("id").text()).collect();
                assert_eq!(ids, *expected, "{what}");
                assert_eq!(json.at("rangeIsCut").canonical(), "true", "{what}");
            }
            // The number that is asked for is found on both sides of the hole.
            if git.is_none() || has_graph {
                let count = expected[0].len();
                for (most, has_more) in [(count - 1, "true"), (count, "false")] {
                    let json = repo.register(&["log", "-n", &most.to_string(), "--json"]);
                    let json = json.ok().json();
                    assert_eq!(json.at("commits").items().len(), most);
                    assert_eq!(json.at("hasMore").canonical(), has_more);
                }
            }
            std::fs::rename(&away, &file).unwrap();
        }
    });
}

// REQ-NFR-009, REQ-QUERY-002, ARCHITECTURE §5.7: a commit-graph leads past a missing commit, also when that is found only in
// the second piece, and the number of commits in a refusal is that of the ones that can be shown.
#[test]
fn a_long_log_with_a_missing_commit() {
    let sandbox = Sandbox::new();
    // The side is older than the 1,100 commits of the other line, or newer.
    for (name, at) in [("older", AT), ("newer", 1_766_600_000)] {
        let repo = sandbox.empty_repo(name, Format::Sha1);
        add_commits(&repo, 1, |_| "Base".to_string());
        repo.git(&["reset", "-q", "--hard", "main"]);
        repo.git(&["checkout", "-q", "-b", "side"]);
        let ids = [0, 1, 2].map(|number| {
            let message = format!("Side {number}");
            let args = ["commit", "-q", "--allow-empty", "-m", &message];
            repo.env.git_at(&repo.dir, at + number, &args, b"").ok();
            repo.head()
        });
        add_commits(&repo, 1_100, |number| format!("Commit {number}"));
        repo.git(&["checkout", "-q", "main"]);
        let args = ["merge", "-q", "--no-ff", "-m", "Merge", "side"];
        repo.env.git_at(&repo.dir, 1_766_700_000, &args, b"").ok();
        repo.git(&["commit-graph", "write", "--reachable"]);
        repo.register(&["init"]).ok();
        let listed = repo.git(&["rev-list", "main"]);
        lose(&repo, &ids[1]);

        // The oldest of the side lies behind the missing one.
        let mut expected: Vec<&str> = listed.lines().collect();
        expected.retain(|id| !ids[..2].contains(&id.to_string()));
        assert_eq!(expected.len(), 1_103);
        let json = repo.register(&["log", "--json"]).ok().json();
        let found = json.at("commits").items().iter();
        let found: Vec<&str> = found.map(|one| one.at("id").text()).collect();
        assert!(found == expected, "{name}: {} commits", found.len());
        assert_eq!(json.at("rangeIsCut").canonical(), "true");
        let run = repo.register(&["log"]).ok().out();
        assert_eq!(run.lines().count(), 1_105, "{name}");
        if name == "newer" {
            let run = repo.register(&["show", "main~1101..main"]);
            run.refused(2).says("has 1,102 commits");
        }
    }
}

// REQ-QUERY-002, REQ-INST-005: arguments that say nothing sensible would give the log of something else.
#[test]
fn arguments_that_are_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for (args, says) in [
        (&["--agent-only", "--no-agent"][..], "--no-agent"),
        (&["-n", "2", "--max-count=2"], "--max-count"),
        (&["-n", "two"], "'two'"),
        (&["-n", "-1"], "'-1'"),
        (&["nope"], "'nope'"),
        (&["nope..HEAD"], "'nope..HEAD'"),
        (&["HEAD:readme.txt"], "'HEAD:readme.txt'"),
        (&["HEAD:readme.txt..HEAD"], "'HEAD:readme.txt..HEAD'"),
        (&["HEAD", "HEAD~1"], "HEAD~1"),
    ] {
        let args = [&["log"], args].concat();
        repo.register(&args).refused(2).says(says);
        let run = repo.register(&[&args[..], &["--json"]].concat());
        let json = run.status(2).json();
        assert_eq!(json.keys(), ["error"], "{args:?}");
    }
    // Ranges that Git takes and that have no commit.
    for range in ["..", "HEAD~1^@", "^HEAD"] {
        assert_eq!(repo.register(&["log", range]).ok().out(), "", "{range}");
    }
}

// REQ-QUERY-002, REQ-INST-005: a repository that was just made has nothing to list, which is no mistake of the person. A name
// that was typed and names nothing is one, also there.
#[test]
fn the_log_of_a_branch_without_a_commit() {
    const NOTHING: &str = "There is no commit on this branch yet, so there is nothing to list.\n";
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        for format in [Format::Sha1, Format::Sha256] {
            let repo = sandbox.empty_repo(&format!("{format:?}"), format);
            repo.register(&["init"]).ok();
            let is_empty = |args: &[&str]| {
                let args = [&["log"], args].concat();
                let run = repo.register(&args);
                assert_eq!((run.ok().out(), run.err()), (NOTHING.into(), "".into()));
                let json = repo
                    .register(&[&args[..], &["--json"]].concat())
                    .ok()
                    .json();
                assert_eq!(json.at("commits").items().len(), 0);
                for name in ["rangeIsCut", "mayBeIncomplete", "hasMore", "queueNotRead"] {
                    assert_eq!(json.at(name).canonical(), "false", "{name}");
                }
            };
            for args in [
                &[][..],
                &["HEAD"],
                &["-n", "3"],
                &["--agent-only"],
                &["--no-agent"],
            ] {
                is_empty(args);
            }
            for range in ["main", "HEAD~3..HEAD", "nope", "@", "-x"] {
                let args = ["log", "--", range];
                let run = repo.register(&args);
                run.refused(2).says(&format!("'{range}'"));
                run.says(" There is no commit on this branch yet.\n");
                let json = repo
                    .register(&["log", "--json", "--", range])
                    .status(2)
                    .json();
                assert_eq!(json.keys(), ["error"], "{range}");
            }

            // Another branch has commits and this one has none.
            repo.commit("One");
            assert_eq!(repo.register(&["log"]).ok().out().lines().count(), 1);
            repo.git(&["checkout", "-q", "--orphan", "new"]);
            is_empty(&[]);
            assert_eq!(
                repo.register(&["log", "main"]).ok().out().lines().count(),
                1
            );

            // A branch whose ref is damaged has commits that nobody finds.
            repo.git(&["checkout", "-q", "main"]);
            repo.register(&["log", "nope"])
                .refused(2)
                .hides("no commit on this branch");
            std::fs::write(repo.git_dir().join("refs/heads/main"), "").unwrap();
            let run = repo.register(&["log"]);
            run.refused(2).hides("no commit on this branch");
        }
    });
}
