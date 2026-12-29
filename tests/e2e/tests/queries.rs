//! `link`, `unlink`, `show`, `sessions` and `transcript`, written from the specification before the commands existed.
//!
//! Where the specification does not name an option or a word of the output, the test looks for the value and not for
//! the place it stands in. What had to be guessed is in the constants below, in one place.

use std::time::{SystemTime, UNIX_EPOCH};

use e2e::transport::with_each_git;
use e2e::{
    Format, Json, Repo, Sandbox, Started, Store, Transcript, fake, link_record, session_id,
    void_record,
};

/// REQ-LINK-009: "queries hide voided links unless asked for them". The option is named in DECISIONS D28 only.
const SHOW_WITHDRAWN: &str = "--all";
/// REQ-QUERY-005 asks for "a kind filter (`prompt`, `tool`, `response`)" and gives no name for the option: a guess.
const KIND: &str = "--kind";
/// REQ-QUERY-005 asks for "filters for provider, commit range and path" and gives no names. This one is a guess from
/// the option of `import`; the other two are not guessed and not tested.
const PROVIDER: &str = "--provider";

const SESSION: &str = "my-agent:run_1";
const AGENT: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The transcript that the tests about output use: a prompt, a commit, an edit, an answer.
fn sample(repo: &Repo) -> Transcript {
    Transcript::new("my-agent", "run_1")
        .header("agent", "My Agent")
        .header("model", "m-1")
        .cwd(&repo.dir)
        .prompt("Pick up issue 1.")
        .shell("git commit -m x", "[main 3f78685] x")
        .edit(&repo.dir.join("src/main.txt"))
        .response("All is done.")
}

/// A repository in which the sample is recorded.
fn with_sample(sandbox: &Sandbox) -> Repo {
    let repo = sandbox.registered("code");
    repo.register(&["import", &sample(&repo).save(&sandbox.path("t.jsonl"))])
        .ok();
    repo
}

/// The IDs of the Voids of a pair that no manual link answers (FORMATS §3.2).
fn open_voids(store: &Store, commit: &str, session: &str) -> Vec<String> {
    let of_the_pair = |class: &str| -> Vec<(String, Json)> {
        store
            .records(class)
            .into_iter()
            .filter(|(_, record)| {
                record.at("commit").text() == commit && record.at("session").text() == session
            })
            .collect()
    };
    let answered: Vec<String> = of_the_pair("links")
        .iter()
        .filter_map(|(_, link)| link.get("after"))
        .flat_map(|after| {
            after
                .items()
                .iter()
                .map(|id| id.text().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    let mut open: Vec<String> = of_the_pair("voids")
        .iter()
        .map(|(path, _)| path.rsplit('/').next().unwrap().to_string())
        .filter(|id| !answered.contains(id))
        .collect();
    open.sort();
    open
}

// ------------------------------------------------------------------------------------------------------------ link

// REQ-LINK-009, REQ-LINK-001, REQ-STORE-006: a person's link would not be recorded, or in a form that another clone
// refuses.
#[test]
fn link_records_a_manual_link() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        let repo = sandbox.repo_with(format.name(), format);
        repo.register(&["init"]).ok();
        let start = now();
        repo.register_watched(&["link", &repo.head(), SESSION]).ok();
        let end = now();
        let links = repo.store().records("links");
        assert_eq!(links.len(), 1, "{links:?}");
        let (path, link) = &links[0];
        let at = link.at("at").number();
        assert!(
            (start..=end).contains(&at),
            "the time {at} is not between {start} and {end}"
        );
        let expected = link_record(
            &repo.head(),
            SESSION,
            at,
            r#""kind":"manual","evidence":[]"#,
        );
        assert_eq!((path.clone(), link.canonical().into_bytes()), expected);
        repo.store().assert_sound();
    }
}

// REQ-LINK-004: a script that links twice would fail, or grow the register.
#[test]
fn the_same_link_again_succeeds_and_writes_nothing() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let before = repo.store().picture();
    // More than a second later the time of a new record would be another one, so wait for the clock.
    let start = now();
    while now() == start {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    repo.register(&["link", "HEAD", SESSION]).ok();
    repo.register(&["link", &repo.head(), SESSION]).ok();
    before.assert_same(&repo.store().picture());
}

// REQ-LINK-009: a person would have to type a commit's whole ID.
#[test]
fn a_commit_can_be_named_as_in_git() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let (first, second) = (repo.git(&["rev-parse", "HEAD~1"]), repo.head());
    repo.git(&[
        "tag",
        "-a",
        "v1",
        "-m",
        "a tag that is an object of its own",
        "HEAD~1",
    ]);
    for (n, (name, commit)) in [
        ("HEAD", &second),
        ("main", &second),
        ("HEAD~1", &first),
        ("v1", &first),
        (&second[..10], &second),
    ]
    .iter()
    .enumerate()
    {
        let session = format!("my-agent:run_{n}");
        repo.register(&["link", name, &session]).ok();
        let links = repo.store().records("links");
        let link = links
            .iter()
            .find(|(_, link)| link.at("session").text() == session)
            .expect("the link");
        assert_eq!(&link.1.at("commit").text(), commit, "{name}");
    }
    repo.store().assert_sound();
}

// REQ-LINK-009, REQ-INST-005, REQ-NFR-008: a typing error, or a name made to look like an option, would be recorded.
#[test]
fn link_and_unlink_refuse_what_is_no_commit_or_no_session() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    let long = format!("my-agent:{}", "a".repeat(129));
    for command in ["link", "unlink"] {
        for args in [
            &["no-such-branch", SESSION][..],
            &[&tree, SESSION],
            &["--all", SESSION],
            &["HEAD", "run_1"],
            &["HEAD", "My-Agent:run_1"],
            &["HEAD", "my-agent:"],
            &["HEAD", "my-agent:a/b"],
            &["HEAD", &long],
            &["HEAD"],
            &[],
            &["HEAD", SESSION, "extra"],
        ] {
            let args = [&[command], args].concat();
            let run = repo.register_watched(&args);
            run.refused(2);
            assert!(!run.err().contains("no command"), "{}", run.describe());
        }
    }
    assert!(repo.store().ledger().is_empty(), "something was recorded");
}

// REQ-LINK-003: a session that nobody captured could not be linked, or would look like one that is there.
#[test]
fn a_session_without_a_transcript_can_be_linked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&["link", "HEAD", SESSION]).ok();
    repo.register_watched(&["show", "HEAD"])
        .ok()
        .says(SESSION)
        .says("never captured");
}

// REQ-LINK-004: evidence would be lost, or one link shown as many.
#[test]
fn different_evidence_is_one_link_with_all_of_it() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let head = repo.head();
    repo.store().add_records(&[
        link_record(&head, SESSION, 1_766_430_000, AGENT),
        link_record(
            &head,
            SESSION,
            1_766_430_050,
            r#""kind":"agent","evidence":["files:2","tool-commit"]"#,
        ),
    ]);
    let run = repo.register_watched(&["show", "HEAD"]);
    run.ok()
        .says("agent")
        .says("env:my-agent")
        .says("tool-commit")
        .says("files:2");
    let json = repo.register(&["show", "HEAD", "--json"]);
    let document = json.ok().json();
    let count = |document: &Json, word: &str| {
        document
            .strings()
            .iter()
            .filter(|text| **text == word)
            .count()
    };
    for tag in ["env:my-agent", "files:2", "tool-commit"] {
        assert!(count(&document, tag) >= 1, "no {tag}\n{}", json.describe());
    }
    assert_eq!(
        count(&document, "agent"),
        1,
        "one link is shown more than once\n{}",
        json.describe()
    );
    // A person's link is another kind, and stands after what was observed (FORMATS §3.1).
    repo.register(&["link", "HEAD", SESSION]).ok();
    let document = repo.register(&["show", "HEAD", "--json"]).ok().json();
    let kinds: Vec<&str> = document
        .strings()
        .into_iter()
        .filter(|text| ["agent", "manual"].contains(text))
        .collect();
    assert_eq!(kinds, ["agent", "manual"], "{document:?}");
    repo.store().assert_sound();
}

// ---------------------------------------------------------------------------------------------------------- unlink

// REQ-LINK-009, REQ-LEDGER-001: a mistaken link could not be taken back, or taking it back would remove a record.
#[test]
fn unlink_withdraws_and_link_corrects_any_number_of_times() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let (store, head) = (repo.store(), repo.head());
    store.add_records(&[link_record(&head, SESSION, 1_766_430_000, AGENT)]);
    let mut earlier = store.ledger();
    // As fast as the machine goes, so that several fall into one second.
    for round in 1..=4 {
        repo.register_watched(&["unlink", "HEAD", SESSION]).ok();
        assert_eq!(
            store.records("voids").len(),
            round,
            "each withdrawal is a record of its own"
        );
        assert_eq!(open_voids(&store, &head, SESSION).len(), 1);
        repo.register(&["show", "HEAD"]).ok().hides(SESSION);
        repo.register(&["show", "HEAD", SHOW_WITHDRAWN])
            .ok()
            .says(SESSION);
        // Withdrawn already: nothing to write.
        let before = store.picture();
        repo.register(&["unlink", "HEAD", SESSION]).ok();
        before.assert_same(&store.picture());

        let open = open_voids(&store, &head, SESSION);
        repo.register_watched(&["link", "HEAD", SESSION]).ok();
        assert_eq!(open_voids(&store, &head, SESSION), Vec::<String>::new());
        let links = store.records("links");
        let answers = links.iter().filter(|(_, link)| {
            link.get("after").is_some_and(|after| {
                after
                    .items()
                    .iter()
                    .map(Json::text)
                    .eq(open.iter().map(String::as_str))
            })
        });
        assert_eq!(answers.count(), 1, "one link that answers {open:?}");
        repo.register(&["show", "HEAD"])
            .ok()
            .says(SESSION)
            .says("manual");
        let now = store.ledger();
        for (path, bytes) in &earlier {
            assert_eq!(now.get(path), Some(bytes), "{path} was changed");
        }
        earlier = now;
        store.assert_sound();
    }
}

// REQ-LINK-009: a second `unlink` within the second of one that was answered would have no effect. FORMATS §3.2: it takes the
// first time for which no link names the Void in advance. Here links name those of the next minute, so that the test
// does not depend on how fast the commands run.
#[test]
fn unlink_takes_a_second_that_no_link_has_answered() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let (store, head) = (repo.store(), repo.head());
    let start = now();
    let mut named: Vec<String> = (start..start + 64)
        .map(|at| {
            void_record(&head, SESSION, at)
                .0
                .rsplit('/')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    named.sort();
    let links: Vec<_> = named
        .chunks(16)
        .map(|ids| {
            let after = format!(
                r#""kind":"manual","evidence":[],"after":["{}"]"#,
                ids.join(r#"",""#)
            );
            link_record(&head, SESSION, start, &after)
        })
        .collect();
    store.add_records(&links);
    repo.register(&["show", "HEAD"]).ok().says(SESSION);
    repo.register_watched(&["unlink", "HEAD", SESSION]).ok();
    assert_eq!(
        open_voids(&store, &head, SESSION).len(),
        1,
        "the withdrawal was answered before it was made"
    );
    assert!(store.records("voids")[0].1.at("at").number() >= start + 64);
    repo.register(&["show", "HEAD"]).ok().hides(SESSION);
    store.assert_sound();
}

// REQ-LINK-009: a link that a hook observes after the withdrawal would bring it back; or a person's correction would bring
// back what was observed, too.
#[test]
fn a_withdrawal_covers_what_is_observed_later() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let head = repo.head();
    repo.register(&["unlink", "HEAD", SESSION]).ok();
    repo.store()
        .add_records(&[link_record(&head, SESSION, now() + 100, AGENT)]);
    repo.register(&["show", "HEAD"]).ok().hides(SESSION);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let shown = repo.register(&["show", "HEAD"]);
    shown
        .ok()
        .says(SESSION)
        .says("manual")
        .hides("env:my-agent");
}

// REQ-LINK-009: after two clones withdrew a link on their own, one `link` would not be enough, or would hide that one of
// the withdrawals was never answered.
#[test]
fn link_answers_every_open_withdrawal() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let (store, head) = (repo.store(), repo.head());
    // Seventeen withdrawals from other clones: more than one record can answer (FORMATS §3.1: at most 16).
    let voids: Vec<_> = (0..17)
        .map(|n| void_record(&head, SESSION, 1_766_430_000 + n))
        .collect();
    store.add_records(&voids);
    let open = open_voids(&store, &head, SESSION);
    assert_eq!(open.len(), 17);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let mut after: Vec<Vec<String>> = store
        .records("links")
        .iter()
        .map(|(_, link)| {
            link.at("after")
                .items()
                .iter()
                .map(|id| id.text().to_string())
                .collect()
        })
        .collect();
    after.sort();
    let mut expected = [open[..16].to_vec(), open[16..].to_vec()];
    expected.sort();
    assert_eq!(after, expected, "in sorted order, 16 for each record");
    repo.register(&["show", "HEAD"]).ok().says(SESSION);
    store.assert_sound();
}

// REQ-STORE-007: several people or scripts that link at the same moment would lose links.
#[test]
fn eight_links_at_the_same_moment() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let sessions: Vec<String> = (0..8).map(|n| format!("my-agent:run_{n}")).collect();
    let start = |session: &String| {
        let args = ["link", "HEAD", session];
        (repo.start(&args), args.map(str::to_string).to_vec())
    };
    repo.finish_all(sessions.iter().map(start).collect());
    let mut named: Vec<String> = repo
        .store()
        .records("links")
        .iter()
        .map(|(_, link)| link.at("session").text().to_string())
        .collect();
    named.sort();
    assert_eq!(named, sessions);
    repo.store().assert_sound();
}

// ------------------------------------------------------------------------------------------------------------ show

// REQ-QUERY-001, REQ-LINK-006: a reviewer would not see which session made a commit, or why the tool says so.
#[test]
fn show_lists_the_sessions_of_a_commit() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let (first, second) = (repo.git(&["rev-parse", "HEAD~1"]), repo.head());
    repo.store().add_records(&[
        link_record(&second, SESSION, 1_766_430_000, AGENT),
        link_record(
            &first,
            "my-agent:other",
            1_766_430_000,
            r#""kind":"assisted","evidence":["files:3"]"#,
        ),
    ]);
    let run = repo.register_watched(&["show", "HEAD"]);
    run.ok()
        .says(&second[..7])
        .says(SESSION)
        .says("m-1")
        .says("2026-01-05")
        .says("agent")
        .says("env:my-agent");
    // The title and the first prompt, because the transcript is here.
    run.says("Pick up issue 1.")
        .hides("my-agent:other")
        .is_safe_for_a_terminal();
    // Several commits.
    let run = repo.register(&["show", "HEAD", "HEAD~1"]);
    run.ok()
        .says(SESSION)
        .says("my-agent:other")
        .says("assisted")
        .says("files:3")
        .says("never captured");
    // In JSON, by the whole ID.
    let run = repo.register_watched(&["show", "HEAD", "HEAD~1", "--json"]);
    let document = run.ok().json();
    assert_eq!(document.get("error"), None);
    for value in [
        &first,
        &second,
        SESSION,
        "my-agent:other",
        "agent",
        "assisted",
        "env:my-agent",
        "files:3",
        "m-1",
    ] {
        assert!(
            document.strings().contains(&value),
            "no {value}\n{}",
            run.describe()
        );
    }
}

// REQ-QUERY-001: a commit without a session would look like an error in a script.
#[test]
fn show_of_a_commit_without_a_session() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let run = repo.register(&["show", "HEAD"]);
    run.ok().hides(SESSION);
    assert!(
        !run.out().trim().is_empty(),
        "nothing is said\n{}",
        run.describe()
    );
    let run = repo.register(&["show", "HEAD", "--json"]);
    assert_eq!(run.ok().json().get("error"), None);
    let run = repo.register(&["show", "no-such-branch"]);
    run.refused(2).says("no-such-branch");
}

// REQ-CAPTURE-005: two states of one session would be shown as if there was one.
#[test]
fn a_session_in_two_states_is_shown_as_diverged() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let other = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Another beginning");
    repo.register(&["import", &other.save(&sandbox.path("t.jsonl"))])
        .ok();
    repo.register(&["link", "HEAD", SESSION]).ok();
    repo.register(&["show", "HEAD"]).ok().says("diverged");
    repo.register(&["sessions"]).ok().says("diverged");
    // The one with more bytes is read (FORMATS §3.3).
    repo.register(&["transcript", SESSION])
        .ok()
        .says("All is done.")
        .hides("Another beginning");
}

// -------------------------------------------------------------------------------------------------------- sessions

// REQ-QUERY-005: a person would not find a session again.
#[test]
fn sessions_lists_every_session() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let other = Transcript::new("other-agent", "run_9").prompt("Something else");
    repo.register(&["import", &other.save(&sandbox.path("o.jsonl"))])
        .ok();
    let run = repo.register_watched(&["sessions"]);
    run.ok()
        .says(SESSION)
        .says("other-agent:run_9")
        .says("Pick up issue 1.")
        .is_safe_for_a_terminal();
    let run = repo.register_watched(&["sessions", "--json"]);
    let document = run.ok().json();
    for key in [SESSION, "other-agent:run_9"] {
        assert!(
            document.strings().contains(&key),
            "no {key}\n{}",
            run.describe()
        );
    }
    repo.register(&["sessions", PROVIDER, "other-agent"])
        .ok()
        .says("other-agent:run_9")
        .hides(SESSION);
}

// REQ-QUERY-005, REQ-QUERY-006: a register with nothing in it would be an error, or an empty document.
#[test]
fn queries_of_an_empty_register() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&["sessions"]).ok();
    repo.register(&["show", "HEAD"]).ok();
    for args in [&["sessions", "--json"][..], &["show", "HEAD", "--json"]] {
        assert_eq!(repo.register(args).ok().json().get("error"), None);
    }
    let run = repo.register(&["transcript", SESSION]);
    run.refused(2).says(SESSION);
}

// REQ-QUERY-001, REQ-QUERY-005, REQ-LINK-009, REQ-LINEAGE-002, REQ-INST-005: in a repository that was just made a person would
// look for a mistake in the name. It says that there is no commit, and only where that is so.
#[test]
fn a_name_on_a_branch_without_a_commit() {
    const NONE_YET: &str = " There is no commit on this branch yet.\n";
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        for format in [Format::Sha1, Format::Sha256] {
            let repo = sandbox.empty_repo(&format!("{format:?}"), format);
            repo.register(&["init"]).ok();
            // Of each command what it refuses there, and with what name it refuses it where there are commits.
            let commands = |name: &'static str| {
                [
                    vec!["show", name],
                    vec!["show", "--json", name],
                    vec!["link", name, SESSION],
                    vec!["unlink", name, SESSION],
                    vec!["resolve", name],
                    vec!["resolve", "--write", name],
                    vec!["sessions", name],
                    vec!["sessions", name, "--path", "f"],
                    vec!["blame", name, "f"],
                ]
            };
            let ranges = |name: &'static str| {
                let export = ["export", "--format", "agent-trace", name];
                [vec!["stats", name], export.to_vec()]
            };
            let refused = |args: &[&str], is_unborn: bool| {
                let run = repo.register(args);
                run.status(2);
                // Every one of them names what was typed, and the reason stands after it.
                let name = args.iter().find(|arg| arg.starts_with(['H', 'n'])).unwrap();
                run.says(&format!("'{name}'"));
                let is_said = match args.contains(&"--json") {
                    true => run.json().at("error").text().ends_with(NONE_YET.trim_end()),
                    false => run.err().ends_with(NONE_YET),
                };
                assert_eq!(is_said, is_unborn, "{args:?}: {}", run.all());
                let times = run.err().matches("no commit on this branch").count();
                assert_eq!(times, usize::from(is_unborn), "{args:?}");
            };
            let all_refused = |is_unborn: bool| {
                for name in ["nope", "HEAD~7", "nope..HEAD", "HEAD~7..HEAD"] {
                    let takes_range = |args: &Vec<&str>| {
                        !name.contains("..") || !["link", "unlink", "blame"].contains(&args[0])
                    };
                    for args in commands(name).iter().filter(|args| takes_range(args)) {
                        refused(args, is_unborn);
                    }
                    for args in ranges(name) {
                        refused(&args, is_unborn);
                    }
                }
            };
            // REQ-QUERY-005. With no range of our own, the history of a path can be empty.
            let path_alone = || {
                repo.register(&["sessions", "--path", "f"]).ok();
                let run = repo.register(&["sessions", "--path", "f", "--json"]);
                assert!(run.ok().json().at("sessions").items().is_empty());
                repo.register(&["sessions", "--path", "../outside"])
                    .status(2);
            };
            path_alone();
            all_refused(true);
            for args in commands("HEAD") {
                refused(&args, true);
            }
            let records = repo.store().records("links");
            assert!(records.is_empty(), "{records:?}");

            repo.commit("One");
            all_refused(false);
            for args in [["show", "HEAD"], ["sessions", "HEAD"], ["resolve", "HEAD"]] {
                repo.register(&args).ok().hides("no commit on this branch");
            }

            // Another branch has commits and this one has none.
            repo.git(&["checkout", "-q", "--orphan", "new"]);
            all_refused(true);
            path_alone();
            repo.register(&["show", "main"]).ok();

            // A branch whose ref is damaged has commits that nobody finds.
            repo.git(&["checkout", "-q", "main"]);
            std::fs::write(repo.git_dir().join("refs/heads/main"), "").unwrap();
            refused(&["show", "HEAD"], false);
            repo.register(&["sessions", "--path", "f"]).status(2);
        }
    });
}

// ------------------------------------------------------------------------------------------------------ transcript

// REQ-QUERY-005: a transcript could not be read, or an entry would be missing.
#[test]
fn a_transcript_in_every_format() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    let parts = [
        "Pick up issue 1.",
        "git commit -m x",
        "[main 3f78685] x",
        "All is done.",
    ];
    for format in [
        &[][..],
        &["--format", "text"],
        &["--format", "markdown"],
        &["--format", "json"],
    ] {
        let run = repo.register_watched(&[&["transcript", SESSION], format].concat());
        run.ok();
        for part in parts {
            assert!(
                run.out().contains(part),
                "{format:?} does not have {part:?}\n{}",
                run.describe()
            );
        }
    }
    let run = repo.register(&["transcript", SESSION, "--format", "html"]);
    let page = run.ok().out();
    assert!(page.to_lowercase().starts_with("<!doctype html>"), "{page}");
    // One page that loads nothing and runs nothing (ARCHITECTURE §7.6).
    assert!(
        page.contains("default-src 'none'") && !page.to_lowercase().contains("<script"),
        "{page}"
    );
    assert!(
        page.contains("Pick up issue 1.") && page.contains("All is done."),
        "{page}"
    );
    repo.register(&["transcript", SESSION, "--format", "pdf"])
        .refused(2);
}

// REQ-CAPTURE-006, REQ-QUERY-005: a viewer that reads GitLab's format would find other fields. The values are worked out by
// hand from FORMATS §5.2.
#[test]
fn a_transcript_as_an_agent_session_document() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    repo.register(&["link", "HEAD", SESSION]).ok();
    repo.register(&["link", "HEAD~1", SESSION]).ok();
    let run = repo.register(&["transcript", SESSION, "--format", "json"]);
    let view = run.ok().json();
    let mut commits = [repo.head(), repo.git(&["rev-parse", "HEAD~1"])];
    commits.sort();
    let link =
        |commit: &str| format!(r#"{{"type":"commit","ref":"{commit}","title":null,"url":null}}"#);
    let expected = [
        ("contractVersion", "1".to_string()),
        ("id", format!("\"{}\"", session_id(SESSION))),
        ("title", "\"Pick up issue 1.\"".to_string()),
        ("status", "\"finished\"".to_string()),
        ("statusLabel", "\"Finished\"".to_string()),
        ("provider.kind", "\"my-agent\"".to_string()),
        ("provider.agent", "\"My-Agent\"".to_string()),
        ("provider.label", "\"My-Agent\"".to_string()),
        ("provider.model", "\"m-1\"".to_string()),
        ("actor", "null".to_string()),
        ("summary", "null".to_string()),
        // Entries at 0, 10 (to 11), 20 and 30 seconds after midnight.
        ("startedAt", "\"2026-01-05T00:00:00Z\"".to_string()),
        ("endedAt", "\"2026-01-05T00:00:30Z\"".to_string()),
        (
            "links",
            format!("[{},{}]", link(&commits[0]), link(&commits[1])),
        ),
        ("metrics.steps", "4".to_string()),
        ("metrics.costUsd", "null".to_string()),
        ("metrics.activeDurationMs", "30000".to_string()),
        ("transcript.0.kind", "\"prompt\"".to_string()),
        ("transcript.0.text", "\"Pick up issue 1.\"".to_string()),
        ("transcript.1.kind", "\"tool\"".to_string()),
        ("transcript.1.tool.name", "\"Bash\"".to_string()),
        (
            "transcript.1.tool.args",
            r#"{"command":"git commit -m x"}"#.to_string(),
        ),
        (
            "transcript.1.tool.result",
            "\"[main 3f78685] x\"".to_string(),
        ),
        ("transcript.1.tool.status", "\"success\"".to_string()),
        ("transcript.2.tool.name", "\"Edit\"".to_string()),
        ("transcript.3.kind", "\"response\"".to_string()),
        ("transcript.3.actor", "null".to_string()),
        ("access.level", "\"full\"".to_string()),
        ("access.reason", "\"local\"".to_string()),
        ("access.transcriptAvailable", "true".to_string()),
        ("access.redacted", "[]".to_string()),
        ("origin.adapter", "\"gitregister\"".to_string()),
        ("origin.nativeId", "\"run_1\"".to_string()),
        ("origin.url", "null".to_string()),
    ];
    for (path, value) in expected {
        assert_eq!(
            *view.at(path),
            Json::parse(&value).unwrap(),
            "{path}\n{}",
            run.describe()
        );
    }
    assert_eq!(view.at("transcript").items().len(), 4);
}

// REQ-QUERY-005: a person who wants the prompts would have to read everything.
#[test]
fn a_transcript_by_kind() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    for (kind, has) in [
        ("prompt", "Pick up issue 1."),
        ("tool", "[main 3f78685] x"),
        ("response", "All is done."),
    ] {
        // The view has the entries alone; the other formats show the title at the top as well.
        let run = repo.register(&["transcript", SESSION, "--format", "json", KIND, kind]);
        let view = run.ok().json();
        let kinds: Vec<&str> = view
            .at("transcript")
            .items()
            .iter()
            .map(|entry| entry.at("kind").text())
            .collect();
        assert!(
            !kinds.is_empty() && kinds.iter().all(|other| *other == kind),
            "{kinds:?}"
        );
        repo.register(&["transcript", SESSION, KIND, kind])
            .ok()
            .says(has);
    }
    repo.register(&["transcript", SESSION, KIND, "prompt"])
        .ok()
        .hides("All is done.");
    repo.register(&["transcript", SESSION, KIND, "poem"])
        .refused(2);
}

// REQ-NFR-008, REQ-QUERY-005: a title or a text in a transcript would clear the screen, move the cursor or hide a line of
// the person who reads it.
#[test]
fn no_text_of_a_session_steers_the_terminal() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let evil = "Fix \u{1b}[2J\u{1b}]0;x\u{7}\u{9b}31m\u{202e}\u{200b}\u{e0041}it";
    let file = Transcript::new("my-agent", "run_1")
        .prompt(evil)
        .shell(evil, evil)
        .line(evil)
        .response(evil)
        .save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file])
        .ok()
        .is_safe_for_a_terminal();
    repo.register(&["link", "HEAD", SESSION]).ok();
    for args in [
        &["show", "HEAD"][..],
        &["show", "HEAD", "--json"],
        &["sessions"],
        &["sessions", "--json"],
        &["transcript", SESSION],
        &["transcript", SESSION, "--format", "markdown"],
        &["transcript", SESSION, "--format", "html"],
        &["transcript", SESSION, "--format", "json"],
        &["status"],
        &["doctor"],
    ] {
        repo.register(args).ok().is_safe_for_a_terminal();
    }
    // A program that reads the document gets the text as it was.
    let view = repo
        .register(&["transcript", SESSION, "--format", "json"])
        .ok()
        .json();
    assert_eq!(view.at("transcript.0.text").text(), evil);
}

// REQ-REDACT-001, REQ-NFR-006: a query would show a secret that the register does not even hold.
#[test]
fn a_query_shows_the_redacted_text() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let secret = fake::letters(21, 24);
    let file = Transcript::new("my-agent", "run_1")
        .prompt(&format!("Use {}={secret}", ["DB_PASS", "WORD"].concat()))
        .save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    repo.register(&["link", "HEAD", SESSION]).ok();
    for args in [
        &["show", "HEAD"][..],
        &["sessions"],
        &["transcript", SESSION],
    ] {
        repo.register(args)
            .ok()
            .hides(&secret)
            .says("[REDACTED:assignment]");
    }
}

// REQ-INST-005: `git register transcript … | head` would end with a panic or an error message.
#[test]
fn a_query_whose_output_is_closed_ends_quietly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    // More than a pipe holds, so that the command is still writing when nobody reads.
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .grow_to(1_000_000)
        .save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    repo.register(&["link", "HEAD", SESSION]).ok();
    for args in [
        &["show", "HEAD"][..],
        &["sessions"],
        &["transcript", SESSION],
        &["transcript", SESSION, "--format", "json"],
        &["transcript", SESSION, "--format", "html"],
        &["transcript", SESSION, "--format", "markdown"],
    ] {
        let run = Started::with_closed_stdout(repo.env.register_command(&repo.dir, args)).wait();
        assert_eq!(
            (run.status, run.err().as_str()),
            (Some(0), ""),
            "{}",
            run.describe()
        );
    }
}

// --------------------------------------------------------------------------------------------- everywhere, and help

// REQ-STORE-003, REQ-STORE-004: a query would not work where the commit is, or change the repository.
#[test]
fn queries_work_in_every_kind_of_repository() {
    let sandbox = Sandbox::new();
    let sha256 = sandbox.repo_with("sha256", Format::Sha256);
    sha256.make_messy();
    let main = sandbox.repo("main");
    let linked = sandbox.worktree(&main, "topic");
    let bare = sandbox.clone_of(&main, "bare.git", &["--bare"]);
    let shallow = sandbox.clone_of(&main, "shallow", &["--depth=1"]);
    let partial = sandbox.clone_of(&main, "partial", &["--filter=blob:none"]);
    let detached = sandbox.repo("detached");
    detached.git(&["checkout", "-q", "--detach", "HEAD"]);
    let spaces = sandbox.repo("größe 東京");
    for repo in [
        &sha256,
        &linked,
        &bare,
        &shallow,
        &partial,
        &detached,
        &spaces.from_dir("src"),
    ] {
        repo.register(&["init"]).ok();
        repo.register_watched(&["link", "HEAD", SESSION]).ok();
        repo.register_watched(&["show", "HEAD"]).ok().says(SESSION);
        repo.register_watched(&["sessions"]).ok();
        repo.register_watched(&["unlink", "HEAD", SESSION]).ok();
        repo.register_watched(&["show", "HEAD"]).ok().hides(SESSION);
        repo.store().assert_sound();
    }
    // The linked worktree wrote into the store of the main one.
    main.register_watched(&["show", "HEAD", SHOW_WITHDRAWN])
        .ok()
        .says(SESSION);
}

// REQ-NFR-009: a commit that a shallow clone does not have would be reported as one without sessions.
#[test]
fn a_commit_that_a_shallow_clone_lacks() {
    let sandbox = Sandbox::new();
    let source = sandbox.repo("source");
    let first = source.git(&["rev-parse", "HEAD~1"]);
    let repo = sandbox.clone_of(&source, "code", &["--depth=1"]);
    repo.register(&["init"]).ok();
    repo.store()
        .add_records(&[link_record(&first, SESSION, 1_766_430_000, AGENT)]);
    // ARCHITECTURE §7.3: "Direct lookups work."
    repo.register_watched(&["show", &first]).ok().says(SESSION);
}

// REQ-INST-005, REQ-QUERY-006: the help of a query would not say how to use it, or a script would get text.
#[test]
fn every_query_has_help_and_json_errors() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let commands: [(&str, &[&str]); 5] = [
        ("link", &["<commit>", "<session>"]),
        ("unlink", &["<commit>", "<session>"]),
        ("show", &["--json", SHOW_WITHDRAWN]),
        ("sessions", &["--json", "provider", "range", "path"]),
        (
            "transcript",
            &[
                "<session>",
                "--format",
                "prompt",
                "tool",
                "response",
                "markdown",
                "html",
                "json",
            ],
        ),
    ];
    let program = repo.register(&["--help"]).ok().out();
    for (command, words) in commands {
        assert!(
            program.contains(command),
            "the program's help does not name {command}"
        );
        let help = repo.register(&[command, "--help"]);
        help.ok();
        for word in words {
            assert!(
                help.out().to_lowercase().contains(word),
                "no {word}\n{}",
                help.describe()
            );
        }
    }
    for args in [
        &["show", "no-such-branch", "--json"][..],
        &["sessions", "--bogus", "--json"],
    ] {
        let run = repo.register(args);
        assert!(
            !run.status(2).json().at("error").text().is_empty(),
            "{}",
            run.describe()
        );
    }
}

// REQ-INST-005: a person in a repository without a store would get a result that looks like "nothing was recorded".
#[test]
fn queries_without_a_store_say_what_to_do() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    for args in [
        &["show", "HEAD"][..],
        &["sessions"],
        &["transcript", SESSION],
    ] {
        // ARCHITECTURE §7.5: status 2 for "no store".
        repo.register_watched(args).refused(2).says("init");
        assert!(!repo.register_dir().exists(), "a query made a store");
    }
}

// REQ-LINK-009, REQ-QUERY-005: a session that `sessions` lists could not be named by the ID that `sessions` gives.
#[test]
fn a_session_known_from_a_link_is_named_by_its_id() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&["link", "HEAD", SESSION]).ok();
    let document = repo.register(&["sessions", "--json"]).ok().json();
    let id = document.at("sessions").items()[0]
        .at("id")
        .text()
        .to_string();
    assert_eq!(id, session_id(SESSION));
    for name in [&id[..], &id[..8]] {
        repo.register_watched(&["unlink", "HEAD", name]).ok();
        assert_eq!(open_voids(&repo.store(), &repo.head(), SESSION).len(), 1);
        // Only the withdrawal and the link that it covers name the session now.
        repo.register_watched(&["link", "HEAD", name]).ok();
        assert!(open_voids(&repo.store(), &repo.head(), SESSION).is_empty());
    }
    let run = repo.register_watched(&["transcript", &id[..8]]);
    run.refused(2).says(SESSION).says("never captured");
    repo.store().assert_sound();
}

// REQ-QUERY-001, REQ-QUERY-005: a question about a range that names a file would be answered for the whole history.
#[test]
fn a_range_from_a_file_or_a_directory_is_refused() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let file = repo.git(&["ls-files"]).lines().next().unwrap().to_string();
    for end in [format!("HEAD:{file}"), "HEAD^{tree}".to_string()] {
        for range in [format!("{end}..HEAD"), format!("HEAD..{end}")] {
            for command in ["show", "sessions"] {
                let run = repo.register_watched(&[command, &range]);
                run.refused(2).says(&range).hides(SESSION);
            }
        }
    }
}

// REQ-QUERY-001, REQ-LINK-009: nobody would see that a link was withdrawn once and that a person brought it back.
#[test]
fn show_all_has_the_history_of_a_pair() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&["link", "HEAD", SESSION]).ok();
    repo.register(&["unlink", "HEAD", SESSION]).ok();
    repo.register(&["show", "HEAD"]).ok().says(SHOW_WITHDRAWN);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let history = |args: &[&str]| -> Vec<bool> {
        let document = repo.register(args).ok().json();
        let commits = document.at("commits").items();
        let session = &commits[0].at("sessions").items()[0];
        let withdrawals = session.at("withdrawals").items().iter();
        withdrawals
            .map(|one| {
                assert!(one.at("at").text().ends_with('Z'));
                *one.at("answered") == Json::parse("true").unwrap()
            })
            .collect()
    };
    let all = ["show", "HEAD", SHOW_WITHDRAWN];
    assert_eq!(history(&["show", "HEAD", "--json"]), [true]);
    let run = repo.register_watched(&all);
    run.ok().says(SESSION).says("withdrawn");
    repo.register(&["show", "HEAD"]).ok().hides("withdrawn");
    repo.register(&["unlink", "HEAD", SESSION]).ok();
    assert_eq!(history(&[&all[..], &["--json"]].concat()), [true, false]);
}

// REQ-NFR-007, REQ-QUERY-005: a clone with an older gitregister would report that nobody worked on a commit.
#[test]
fn a_link_of_a_newer_version_is_not_passed_over() {
    let sandbox = Sandbox::new();
    for (class, kind) in [("links", "link"), ("voids", "void")] {
        let repo = sandbox.registered(class);
        let head = repo.head();
        let record = format!("{{\"commit\":\"{head}\",\"t\":\"{kind}\",\"v\":2}}");
        let id = e2e::sha256::hex(record.as_bytes());
        let path = format!("{class}/{}/{head}/{id}", &head[..2]);
        repo.store().add_records(&[(path, record.into_bytes())]);
        for args in [&["sessions"][..], &["sessions", "HEAD"], &["show", "HEAD"]] {
            repo.register_watched(args).ok().says("newer gitregister");
            let document = repo.register(&[args, &["--json"]].concat()).ok().json();
            let flag = document.at("mayBeIncomplete");
            assert_eq!(*flag, Json::parse("true").unwrap(), "{args:?}");
        }
    }
}

// REQ-NFR-007, REQ-QUERY-005, REQ-QUERY-006: a reader of the document would take the commits of a session for all of them.
#[test]
fn a_transcript_says_that_a_newer_version_recorded_links() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let head = repo.head();
    let answer = || {
        let json = repo.register(&["transcript", SESSION, "--json"]);
        let document = json.ok().json();
        let links = document.at("links").items().iter();
        let links: Vec<String> = links.map(|one| one.at("ref").text().to_string()).collect();
        assert_eq!(links, std::slice::from_ref(&head));
        let redacted = document.at("access").at("redacted").items().iter();
        redacted
            .map(|one| one.text().to_string())
            .collect::<Vec<_>>()
    };
    assert!(answer().is_empty());
    let record = format!("{{\"commit\":\"{head}\",\"t\":\"void\",\"v\":2}}");
    let id = e2e::sha256::hex(record.as_bytes());
    let path = format!("voids/{}/{head}/{id}", &head[..2]);
    repo.store().add_records(&[(path, record.into_bytes())]);
    assert_eq!(answer(), ["links"]);
    let run = repo.register_watched(&["transcript", SESSION]);
    run.ok()
        .says(&head[..12])
        .says("links are of a newer format");
}

// REQ-LEDGER-001, REQ-STORE-001: a query would write a record.
#[test]
fn queries_change_nothing_in_the_store() {
    let sandbox = Sandbox::new();
    let repo = with_sample(&sandbox);
    repo.register(&["link", "HEAD", SESSION]).ok();
    let before = repo.store().picture();
    for (args, status) in [
        (&["show", "HEAD"][..], 0),
        (&["sessions"], 0),
        (&["transcript", SESSION], 0),
        (&["transcript", SESSION, "--format", "html"], 0),
        (&["transcript", "my-agent:nobody"], 2),
    ] {
        repo.register_watched(args).status(status);
        before.assert_same(&repo.store().picture());
    }
}
