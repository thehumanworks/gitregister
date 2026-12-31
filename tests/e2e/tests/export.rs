//! `export --format agent-trace`: REQ-QUERY-007, REQ-PRIV-005 (ARCHITECTURE §5.7, FORMATS §9).

use std::collections::BTreeMap;
use std::path::Path;

use e2e::forge::{Forge, Product};
use e2e::json::quote;
use e2e::reading::{AT, agent_link, quiet_with};
use e2e::transport::with_each_git;
use e2e::{
    Format, Json, Repo, Run, Sandbox, Started, Transcript, session_id, sha256, text, void_record,
};

/// Before the first commit, so that every commit can have these calls.
const PROMPT_AT: u64 = 1_766_361_600;

/// The time of a commit that is not made with the harness.
const COMMIT_AT: u64 = 1_766_430_000;

const EXPORT: [&str; 3] = ["export", "--format", "agent-trace"];
const FILE: &str = "src/app.txt";
const SHARED: &str = "shared.txt";

/// Words that stand in every transcript of these tests and in no record.
const TITLE: &str = "Fix the frobnicator";
const PROMPT: &str = "Fix the frobnicator\nand tell nobody about the zanzibar plan";

const BY_CODEX: &str = "a line that codex wrote\nand a second one of it\n";
const BY_CLAUDE: &str = "a line that claude wrote\n";
const BY_SUB: &str = "a line that a sub-agent wrote\n";
const BY_DEEP: &str = "a line that a sub-agent of it wrote\n";
const BY_HAND: &str = "a line that a person typed\n";

/// Records a session that wrote these texts to files, and gives its key.
fn record(
    sandbox: &Sandbox,
    repo: &Repo,
    provider: &str,
    model: &str,
    wrote: &[(&str, &str)],
) -> String {
    record_as(sandbox, repo, (provider, "one"), None, model, wrote)
}

/// The same for a session with this name, which another one of the provider can have started.
fn record_as(
    sandbox: &Sandbox,
    repo: &Repo,
    (provider, name): (&str, &str),
    parent: Option<&str>,
    model: &str,
    wrote: &[(&str, &str)],
) -> String {
    let mut transcript = Transcript::new(provider, name)
        .header("agent", provider)
        .header("model", model)
        .header("version", "1.2");
    if let Some(parent) = parent {
        transcript = transcript.header("parent", parent);
    }
    transcript = transcript.cwd(&repo.dir).line(&format!(
        r#"{{"kind":"prompt","at":{PROMPT_AT},"text":{}}}"#,
        quote(PROMPT)
    ));
    for (file, content) in wrote {
        transcript = transcript.line(&format!(
            r#"{{"kind":"tool","at":{},"tool":{{"name":"Write","args":{{"content":{}}},"status":"success"}},"files":[{}]}}"#,
            PROMPT_AT + 10,
            quote(content),
            quote(text(&repo.dir.join(file)))
        ));
    }
    let path = transcript.save(&sandbox.path(&format!("{provider}-{name}.jsonl")));
    repo.register(&["import", &path]).ok();
    transcript.key()
}

/// The records of a range. The command leaves the repository as it is, and no text of a transcript is in what it says.
#[track_caller]
fn export(repo: &Repo, range: &[&str]) -> (Vec<Json>, Run) {
    let run = repo.register_watched(&[&EXPORT[..], range].concat());
    run.ok().is_safe_for_a_terminal();
    for words in [TITLE, "zanzibar", "frobnicator", "a line that"] {
        run.hides(words);
    }
    let out = run.out();
    assert!(!out.contains("human"), "{out}");
    let records = out.lines().map(|line| Json::parse(line).unwrap());
    (records.collect(), run)
}

/// Who wrote what of each file of a record: `ai`, or `unknown`, with the first and the last line.
fn said(record: &Json) -> Vec<(String, Vec<String>)> {
    let files = record.at("files").items().iter().map(|file| {
        let conversations = file.at("conversations").items().iter();
        let ranges = conversations.flat_map(|one| {
            let who = one.at("contributor").at("type").text();
            let ranges = one.at("ranges").items().iter();
            ranges.map(move |range| {
                let [start, end] = ["start_line", "end_line"].map(|name| range.at(name).number());
                format!("{who} {start}-{end}")
            })
        });
        (file.at("path").text().to_string(), ranges.collect())
    });
    files.collect()
}

fn expect(of: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    let files = of.iter().map(|(path, ranges)| {
        let ranges = ranges.iter().map(|range| range.to_string());
        (path.to_string(), ranges.collect())
    });
    files.collect()
}

/// The ID of a record, from the words of FORMATS §9.
fn uuid(commit: &str) -> String {
    let digits = sha256::hex(format!("gitregister agent-trace 1\0{commit}").as_bytes());
    let variant = 0x8 | (u8::from_str_radix(&digits[16..17], 16).unwrap() & 0x3);
    format!(
        "{}-{}-8{}-{variant:x}{}-{}",
        &digits[..8],
        &digits[8..12],
        &digits[13..16],
        &digits[17..20],
        &digits[20..32]
    )
}

/// Two commits of the harness; one with lines of two sessions and of a person, and a file of a person; one whose session was
/// never captured; and one that only takes a file away. The last three are linked.
fn history(sandbox: &Sandbox, format: Format) -> Repo {
    let repo = quiet_with(sandbox, format.name(), format);
    let codex = record(sandbox, &repo, "codex", "gpt-6", &[(FILE, BY_CODEX)]);
    let claude = record(
        sandbox,
        &repo,
        "claude-code",
        "claude-opus-5-6",
        &[(FILE, BY_CLAUDE)],
    );
    // What stands between two runs was there before.
    repo.write(FILE, "one\ntwo\n");
    repo.commit("Begin");
    repo.write(FILE, &format!("{BY_CODEX}one\n{BY_CLAUDE}two\n{BY_HAND}"));
    repo.write("by hand \"é\".txt", BY_HAND);
    let id = repo.commit("Write it");
    agent_link(&repo, &id, &codex);
    agent_link(&repo, &id, &claude);
    repo.write("later.txt", BY_CODEX);
    agent_link(&repo, &repo.commit("Later"), "codex:never");
    repo.git(&["rm", "-q", "readme.txt"]);
    agent_link(&repo, &repo.commit("Take away"), &codex);
    repo
}

/// One more commit that is linked to a session, with lines of its own, of a session that it started, and of one that this one
/// started.
fn delegate(sandbox: &Sandbox, repo: &Repo) -> String {
    for (name, parent, text) in [("sub", "one", BY_SUB), ("deep", "sub", BY_DEEP)] {
        let session = ("codex", name);
        record_as(
            sandbox,
            repo,
            session,
            Some(parent),
            "gpt-6-mini",
            &[(SHARED, text)],
        );
    }
    repo.write(SHARED, "one\ntwo\nthree\n");
    repo.commit("Begin to share");
    repo.write(
        SHARED,
        &format!("{BY_SUB}one\n{BY_DEEP}two\n{BY_HAND}three\n"),
    );
    let id = repo.commit("Share");
    agent_link(repo, &id, "codex:one");
    id
}

// REQ-QUERY-007, FORMATS §9: every byte of the records of a repository that is the same each time, for both formats of
// objects. The examples were made from the document by hand, with the version of the program left open.
#[test]
fn the_records_are_those_of_the_example() {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = Sandbox::plain(git);
            let repo = history(&sandbox, format);
            delegate(&sandbox, &repo);
            let (records, run) = export(&repo, &[]);
            let path = format!("fixtures/agent-trace-{}.jsonl", format.name());
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
            let example = std::fs::read_to_string(path).unwrap_or_default();
            let version = env!("CARGO_PKG_VERSION");
            let document = repo.register(&["--version", "--json"]).ok().json();
            assert_eq!(document.at("version").text(), version);
            assert_eq!(run.out(), example.replace("@VERSION@", version));
            assert_eq!(
                run.err(),
                "gitregister: 1 linked session has no transcript here that can be read, so no line is said to be its own. 'gitregister show <commit>' says why.\n"
            );
            let begun = repo.git(&["rev-parse", "HEAD~1"]);
            let listed = repo.git(&["rev-list", "HEAD~5..HEAD"]);
            // The one without a link has no record.
            let listed: Vec<&str> = listed.lines().filter(|id| *id != begun.trim()).collect();
            assert_eq!(records.len(), listed.len());
            for (record, commit) in records.iter().zip(listed) {
                assert_eq!(record.at("vcs").at("revision").text(), commit);
                assert_eq!(record.at("id").text(), uuid(commit));
            }
            // The same again, and the same for the range that names the tip.
            assert_eq!(export(&repo, &["HEAD"]).1.out(), run.out());
        }
    });
}

// REQ-QUERY-007, REQ-PRIV-005: what an agent wrote is its own with its model, what no call holds is nobody's, and so is all of
// a commit whose session has no transcript here.
#[test]
fn who_wrote_the_lines() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        let (records, _) = export(&repo, &[]);
        let [gone, later, wrote] = &records[..] else {
            panic!("{} records", records.len());
        };
        assert_eq!(said(gone), []);
        assert_eq!(said(later), expect(&[("later.txt", &["unknown 1-2"])]));
        // The sessions stand in the order of their IDs.
        let codex_first = session_id("codex:one") < session_id("claude-code:one");
        let ranges: &[&str] = match codex_first {
            true => &["ai 1-2", "ai 4-4", "unknown 6-6"],
            false => &["ai 4-4", "ai 1-2", "unknown 6-6"],
        };
        let by_hand = "by hand \"é\".txt";
        assert_eq!(
            said(wrote),
            expect(&[(by_hand, &["unknown 1-1"]), (FILE, ranges)])
        );
        let conversations = wrote.at("files").items()[1].at("conversations").items();
        for (key, model) in [
            ("codex:one", "openai/gpt-6"),
            ("claude-code:one", "anthropic/claude-opus-5-6"),
        ] {
            let url = format!("urn:gitregister:session:{}", session_id(key));
            let is_its = |one: &&Json| one.get("url").is_some_and(|it| it.text() == url);
            let own = conversations.iter().find(is_its).unwrap();
            assert_eq!(own.at("contributor").at("model_id").text(), model);
        }
        // Two sessions of different agents have no tool in common.
        assert!(wrote.get("tool").is_none() && later.get("tool").is_some());

        // Without the transcripts nobody wrote anything.
        for key in ["codex:one", "claude-code:one"] {
            let id = session_id(key);
            let name = format!("refs/register/sessions/{}/{id}", &id[..2]);
            repo.store().git(&["update-ref", "-d", &name]);
        }
        let (records, run) = export(&repo, &["HEAD~3..HEAD~2"]);
        assert_eq!(
            said(&records[0]),
            expect(&[
                (by_hand, &["unknown 1-1"]),
                (FILE, &["unknown 1-2", "unknown 4-4", "unknown 6-6"])
            ])
        );
        run.says("2 linked sessions have no transcript here that can be read");

        // A range without a link has no record.
        let (records, run) = export(&repo, &["HEAD~4..HEAD~3"]);
        assert!(records.is_empty() && run.all().is_empty());
    });
}

// REQ-QUERY-007, REQ-CAPTURE-010, FORMATS §9 (`startedSessions`): lines of a session that a linked one started are its own, as
// far as `why` looks, and the record says who started it. One that a person withdrew from the commit is not looked at.
#[test]
fn the_lines_of_a_sub_agent() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        let id = delegate(&sandbox, &repo);
        let range = format!("{id}^!");
        let look = || {
            let (records, _) = export(&repo, &[&range]);
            let [record] = &records[..] else {
                panic!("{} records", records.len());
            };
            let conversations = record.at("files").items()[0].at("conversations").items();
            let owner = |line: u64| {
                let has = |one: &&Json| {
                    let mut ranges = one.at("ranges").items().iter();
                    ranges.any(|range| range.at("start_line").number() == line)
                };
                let one = conversations.iter().find(has).unwrap();
                let url = one.get("url").map(|url| url.text().to_string());
                let id = url.map(|url| {
                    url.strip_prefix("urn:gitregister:session:")
                        .unwrap()
                        .to_string()
                });
                let model = one.at("contributor").get("model_id");
                id.map(|id| (id, model.unwrap().text().to_string()))
            };
            let ours = record.at("metadata").at("gitregister");
            let started = ours.get("startedSessions").map(|started| {
                let started = started.items().iter().map(|one| {
                    let session = one.at("session");
                    assert_eq!(
                        session.at("id").text(),
                        session_id(session.at("key").text())
                    );
                    (
                        session.at("key").text().to_string(),
                        one.at("of").text().to_string(),
                    )
                });
                started.collect::<Vec<_>>()
            });
            let names = ours.at("links").items().iter();
            let names: Vec<&str> = names
                .map(|link| link.at("session").at("key").text())
                .collect();
            assert_eq!(names, ["codex:one"]);
            ([1, 3, 5].map(owner), started)
        };
        // The same session as `why` names.
        let why = |line: u64| {
            let place = format!("{SHARED}:{line}");
            let out = repo.register(&["why", "--json", &place]).ok().out();
            let answer = Json::parse(&out).unwrap();
            answer
                .get("session")
                .map(|session| session.at("id").text().to_string())
        };
        let own = |key: &str| Some((session_id(key), "openai/gpt-6-mini".to_string()));
        let (owners, started) = look();
        assert_eq!(owners, [own("codex:sub"), own("codex:deep"), None]);
        for (owner, line) in owners.iter().zip([1, 3, 5]) {
            assert_eq!(owner.as_ref().map(|(id, _)| id.clone()), why(line));
        }
        let mut expected = vec![
            ("codex:sub".to_string(), session_id("codex:one")),
            ("codex:deep".to_string(), session_id("codex:sub")),
        ];
        expected.sort_by_key(|(key, _)| session_id(key));
        assert_eq!(started, Some(expected));

        // One that is withdrawn from the commit: only its own pair counts.
        repo.record(&[void_record(&id, "codex:sub", AT)]);
        let (owners, started) = look();
        assert_eq!(owners, [None, own("codex:deep"), None]);
        assert_eq!(
            started,
            Some(vec![("codex:deep".to_string(), session_id("codex:sub"))])
        );
        assert_eq!((why(1), why(3)), (None, Some(session_id("codex:deep"))));

        // Without its transcript the line is nobody's, and this is said.
        let deep = session_id("codex:deep");
        let name = format!("refs/register/sessions/{}/{deep}", &deep[..2]);
        repo.store().git(&["update-ref", "-d", &name]);
        assert_eq!(look(), ([None, None, None], None));
        export(&repo, &[&range]).1.says(
            "of the sessions that the linked ones started, 1 has no transcript here that can be read, so no line is said to be its own.",
        );
    });
}

// REQ-QUERY-007, FORMATS §9 (`files`): each kind of change.
#[test]
fn every_kind_of_change() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = quiet_with(&sandbox, "code", Format::Sha1);
        let codex = record(
            &sandbox,
            &repo,
            "codex",
            "gpt-6",
            &[("open.txt", BY_CODEX.trim_end()), ("beside.txt", BY_CODEX)],
        );
        let linked = |message: &str| {
            let id = repo.commit(message);
            agent_link(&repo, &id, &codex);
            id
        };
        let only = |id: &str| {
            let range = format!("{id}^!");
            let (records, run) = export(&repo, &[&range]);
            assert_eq!((records.len(), run.err()), (1, String::new()));
            said(&records[0])
        };
        let root = repo.git(&["rev-list", "--max-parents=0", "HEAD"]);
        agent_link(&repo, &root, &codex);
        assert_eq!(
            only(&root),
            expect(&[
                ("readme.txt", &["unknown 1-1"]),
                ("src/main.txt", &["unknown 1-1"])
            ])
        );

        std::fs::write(repo.dir.join("binary"), b"a line\0with a NUL\n").unwrap();
        assert_eq!(only(&linked("Binary")), []);
        let id = linked("Nothing");
        assert_eq!(only(&id), []);
        repo.git(&["mv", "src/main.txt", "src/moved.txt"]);
        assert_eq!(only(&linked("Rename")), []);
        // One that is renamed and changed has only what is new.
        let long: String = (0..9).map(|at| format!("line {at} of it\n")).collect();
        repo.write("long.txt", &long);
        linked("Long");
        repo.git(&["mv", "long.txt", "longer.txt"]);
        repo.write("longer.txt", &format!("{long}and one more\n"));
        assert_eq!(
            only(&linked("Longer")),
            expect(&[("longer.txt", &["unknown 10-10"])])
        );
        repo.git(&["rm", "-q", "src/moved.txt"]);
        assert_eq!(only(&linked("Delete")), []);

        repo.write("open.txt", BY_CODEX.trim_end());
        let open = linked("Without a last line end");
        assert_eq!(only(&open), expect(&[("open.txt", &["ai 1-2"])]));
        let range = format!("{open}^!");
        let hash = format!("sha256:{}", sha256::hex(BY_CODEX.trim_end().as_bytes()));
        export(&repo, &[&range]).1.says(&hash);

        // A merge has what it adds to its first parent.
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.write("beside.txt", BY_CODEX);
        repo.commit("Beside");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("readme.txt", BY_HAND);
        repo.commit("Meanwhile");
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
        let merge = repo.head();
        agent_link(&repo, &merge, &codex);
        assert_eq!(only(&merge), expect(&[("beside.txt", &["ai 1-2"])]));

        // A path that is not UTF-8, which not every filesystem takes.
        let blob = repo.git(&["hash-object", "-w", "readme.txt"]);
        let entry = [format!("100644 {blob}\t").as_bytes(), b"not \xff text\n"].concat();
        let args = ["update-index", "--index-info"];
        repo.env.git_at(&repo.dir, COMMIT_AT, &args, &entry).ok();
        repo.env
            .git_at(&repo.dir, COMMIT_AT, &["commit", "-q", "-m", "Odd"], b"")
            .ok();
        agent_link(&repo, &repo.head(), &codex);
        let (records, _) = export(&repo, &["HEAD^!"]);
        assert_eq!(
            said(&records[0]),
            expect(&[("not \u{fffd} text", &["unknown 1-1"])])
        );
        let ours = records[0].at("metadata").at("gitregister");
        assert_eq!(ours.keys(), ["version", "links", "pathNotUtf8"]);
        assert!(records[0].at("files").items().len() == 1);
    });
}

// REQ-QUERY-007, REQ-NFR-007: a commit whose lines are not here is said to be unread, and nothing is fetched for it.
#[test]
fn a_clone_without_the_lines() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        // The last commit takes a file away, whose content a partial clone does not have. The other clone does not know what the
        // commit before it was made from.
        for (name, option, unread) in [
            ("partial", "--filter=blob:none", 0),
            ("shallow", "--depth=2", 1),
        ] {
            let clone = sandbox.clone_of(&repo, name, &[option]);
            clone.register(&["init"]).ok();
            for back in 0..2 {
                let id = clone.git(&["rev-parse", &format!("HEAD~{back}")]);
                agent_link(&clone, &id, "codex:never");
            }
            let run = clone.register_watched(&EXPORT);
            if git.is_some() && name == "partial" {
                run.refused(2);
                run.says("this is a partial clone");
                assert_eq!(run.out(), "");
                continue;
            }
            let (records, run) = export(&clone, &[]);
            assert_eq!(said(&records[unread]), [], "{name}");
            let is_unread = |record: &Json| {
                let ours = record.at("metadata").at("gitregister");
                ours.get("patchNotRead") == Some(&Json::parse("true").unwrap())
            };
            let are_unread: Vec<bool> = records.iter().map(is_unread).collect();
            assert_eq!(are_unread, [unread == 0, unread == 1], "{name}");
            run.says(match name {
                "partial" => "the lines of 1 commit could not be read here, so its record has no files and 'patchNotRead'. 'git show ",
                _ => "this shallow clone does not have what 1 commit was made from, so its record has no files and 'patchNotRead'.\n",
            });
            assert_eq!(run.err().contains("'git show "), name == "partial");
        }
    });
}

// REQ-QUERY-007, REQ-INST-005: what is refused, with what to do. The output is JSON already.
#[test]
fn arguments_that_are_refused() {
    let sandbox = Sandbox::plain(None);
    let repo = quiet_with(&sandbox, "code", Format::Sha1);
    for (args, says) in [
        (
            &["export"][..],
            "'export' needs --format, which takes 'agent-trace'.",
        ),
        (
            &["export", "--format", "otlp"],
            "'otlp' is no format that is exported: --format takes 'agent-trace'.",
        ),
        (
            &["export", "--format", "agent-trace", "nothing"],
            "Git cannot list the commits of 'nothing'.",
        ),
    ] {
        let run = repo.register_watched(args);
        run.refused(2);
        assert_eq!(run.out(), "", "{args:?}");
        run.says(says);
    }
    // With --json every refusal is a document too.
    let run = repo.register_watched(&["export", "--format", "agent-trace", "--json"]);
    let says = "'export' has no --json: what it prints is JSON already, one document a line. Run 'gitregister help export'.";
    assert_eq!(run.status(2).err(), format!("gitregister: {says}\n"));
    assert_eq!(run.out(), format!("{{\"error\":\"{says}\"}}\n"));
}

// REQ-QUERY-007: a repository that was just made has nothing to export, which is no mistake of the person. Standard output has
// records alone, so it is said beside them, and not of a range without a commit.
#[test]
fn a_branch_without_a_commit() {
    const NOTHING: &str =
        "gitregister: There is no commit on this branch yet, so there is nothing to export.\n";
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        for format in [Format::Sha1, Format::Sha256] {
            let repo = sandbox.empty_repo(&format!("{format:?}"), format);
            repo.register(&["init"]).ok();
            for range in [&[][..], &["HEAD"]] {
                let run = repo.register(&[&EXPORT[..], range].concat());
                assert_eq!((run.ok().out(), run.err()), (String::new(), NOTHING.into()));
            }
            repo.commit("One");
            for range in [&[][..], &["HEAD..HEAD"]] {
                let run = repo.register(&[&EXPORT[..], range].concat());
                assert_eq!((run.ok().out(), run.err()), (String::new(), String::new()));
            }
        }
    });
}

// REQ-QUERY-007, ARCHITECTURE §7.5: a reader that has gone ends it quietly.
#[test]
fn a_reader_that_has_gone_ends_the_export() {
    let sandbox = Sandbox::plain(None);
    let repo = history(&sandbox, Format::Sha1);
    let command = repo.env.register_command(&repo.dir, &EXPORT);
    let run = Started::with_closed_stdout(command).wait();
    assert_eq!(run.ok().err(), "");
}

/// Whether a record says that the lines of its commit were not read.
fn is_unread(record: &Json) -> bool {
    let ours = record.at("metadata").at("gitregister");
    let unread = ours.get("patchNotRead");
    assert!(unread.is_none() || record.at("files").items().is_empty());
    unread.is_some()
}

// REQ-QUERY-007, REQ-NFR-009, DECISIONS D97, FORMATS §9 (`files`): a file is binary when its content says so on one of its sides.
// No attribute, setting or variable takes one out of a record or puts one into it, and `why` names the same session.
#[test]
fn binary_is_what_the_content_says() {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = Sandbox::plain(git);
            let repo = quiet_with(&sandbox, format.name(), format);
            let codex = record(&sandbox, &repo, "codex", "gpt-6", &[("a.lock", BY_CODEX)]);
            let bytes = |name: &str, bytes: &[u8]| {
                std::fs::write(repo.dir.join(name), bytes).unwrap();
            };
            bytes("was.dat", b"a \0 before\n");
            repo.commit("Before");
            repo.write("a.lock", BY_CODEX);
            bytes("is.dat", b"a \0 after\n");
            repo.write("was.dat", BY_HAND);
            let id = repo.commit("Work");
            agent_link(&repo, &id, &codex);
            let range = format!("{id}^!");
            let look = |what: &str, variables: &[(&str, &str)]| {
                let args = [&EXPORT[..], &[&range]].concat();
                let run = repo.env.register_with(&repo.dir, &args, variables);
                assert_eq!(run.ok().err(), "", "{what}");
                let record = Json::parse(&run.out()).unwrap();
                assert_eq!(said(&record), expect(&[("a.lock", &["ai 1-2"])]), "{what}");
                assert!(!is_unread(&record), "{what}");
                let args = ["why", "--json", &id, "a.lock:2"];
                let why = repo.env.register_with(&repo.dir, &args, variables);
                let why = Json::parse(&why.ok().out()).unwrap();
                let named = why.at("session").at("id").text().to_string();
                assert_eq!(named, session_id(&codex), "{what}");
                run.out()
            };
            let plain = look("nothing", &[]);
            let same = |what: &str, variables: &[(&str, &str)]| {
                assert_eq!(look(what, variables), plain, "{what}");
            };
            let attributes = repo.dir.join(".gitattributes");
            let info = repo.git_dir().join("info/attributes");
            std::fs::create_dir_all(info.parent().unwrap()).unwrap();
            for wrong in ["*.lock -diff\n*.dat diff\n", "*.lock binary\n*.dat diff\n"] {
                std::fs::write(&attributes, wrong).unwrap();
                same("uncommitted", &[]);
                std::fs::remove_file(&attributes).unwrap();
                std::fs::write(&info, wrong).unwrap();
                same("info/attributes", &[]);
                std::fs::remove_file(&info).unwrap();
                let of_user = sandbox.file("of-user", wrong);
                repo.git(&["config", "core.attributesFile", &of_user]);
                same("core.attributesFile", &[]);
                repo.git(&["config", "--unset", "core.attributesFile"]);
            }
            // A driver that says so.
            std::fs::write(&info, "*.lock diff=mine\n*.dat diff=mine\n").unwrap();
            for value in ["true", "false"] {
                repo.git(&["config", "diff.mine.binary", value]);
                same("a driver", &[]);
            }
            std::fs::remove_file(&info).unwrap();
            // A size from which Git reads no file to compare it.
            repo.git(&["config", "core.bigFileThreshold", "5"]);
            same("core.bigFileThreshold", &[]);
            repo.git(&["config", "--unset", "core.bigFileThreshold"]);

            // In a later commit, and named as the place to read them from.
            std::fs::write(&attributes, "*.lock -diff\n*.dat diff\n").unwrap();
            let later = repo.commit("Later");
            same("a later commit", &[]);
            std::fs::remove_file(&attributes).unwrap();
            let global = sandbox.file("global", format!("[attr]\n\ttree = {later}\n"));
            same("attr.tree", &[("GIT_CONFIG_GLOBAL", &global)]);
            same("GIT_ATTR_SOURCE", &[("GIT_ATTR_SOURCE", &later)]);
            same("GIT_DIFF_OPTS", &[("GIT_DIFF_OPTS", "-u3")]);
            // With these Git refuses to look into a tree, and nobody was named for a line without a word of why.
            for name in [
                "GIT_ICASE_PATHSPECS",
                "GIT_GLOB_PATHSPECS",
                "GIT_LITERAL_PATHSPECS",
            ] {
                same(name, &[(name, "1")]);
            }

            // Some versions of Git read those of `HEAD` in a repository without a worktree, which the store is.
            let store = repo.store();
            let blob = store.git_run(&["hash-object", "-w", "--stdin"], b"* -diff\n");
            let entry = format!("100644 blob {}\t.gitattributes\n", blob.ok().out().trim());
            let tree = store.git_run(&["mktree"], entry.as_bytes());
            let made = store.git(&["commit-tree", "-m", "x", tree.ok().out().trim()]);
            store.git(&["update-ref", "HEAD", &made]);
            same("HEAD of the store", &[]);
            store.git(&["config", "attr.tree", "HEAD"]);
            same("attr.tree of the store", &[]);
        }
    });
}

// REQ-QUERY-007, REQ-NFR-009, DECISIONS D97: a hunk with lines around it is not what is asked for, whatever the environment says.
#[test]
fn the_lines_around_a_change_are_not_asked_for() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        let plain = export(&repo, &[]).1;
        for value in ["-u3", "--unified=3"] {
            let run = repo
                .env
                .register_with(&repo.dir, &EXPORT, &[("GIT_DIFF_OPTS", value)]);
            assert_eq!((run.ok().out(), run.err()), (plain.out(), plain.err()));
        }
        assert!(!plain.out().contains("patchNotRead"));
    });
}

// REQ-QUERY-007, REQ-QUERY-008, DECISIONS D97: the history of a shallow clone ends where its own list says so, and a commit that was
// made from nothing is compared with nothing, also when the list has it.
#[test]
fn where_the_history_of_a_clone_ends() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = quiet_with(&sandbox, "code", Format::Sha1);
        for name in ["one.txt", "two.txt"] {
            repo.write(name, BY_HAND);
            repo.commit(name);
        }
        repo.git(&["checkout", "-q", "--orphan", "side"]);
        repo.git(&["rm", "-r", "-q", "-f", "."]);
        repo.write("root.txt", BY_HAND);
        let root = repo.commit("A root");
        repo.git(&["checkout", "-q", "main"]);
        let merge = ["merge", "-q", "--no-ff", "--allow-unrelated-histories"];
        repo.git(&[&merge[..], &["-m", "Merge", "side"]].concat());
        // The root is as deep as the clone, and then the list has it, or not.
        for (depth, is_listed, end) in [(2, true, "HEAD~1"), (3, false, "HEAD~2")] {
            let name = format!("depth-{depth}");
            let clone = sandbox.clone_of(&repo, &name, &[&format!("--depth={depth}")]);
            clone.register(&["init"]).ok();
            let listed = std::fs::read_to_string(clone.git_dir().join("shallow")).unwrap();
            assert_eq!(listed.contains(&root), is_listed);
            let end = clone.git(&["rev-parse", end]);
            let ids = clone.git(&["rev-list", "HEAD"]);
            for id in ids.lines() {
                agent_link(&clone, id, "codex:never");
            }
            let (records, run) = export(&clone, &[]);
            assert_eq!(records.len(), ids.lines().count());
            for record in &records {
                let id = record.at("vcs").at("revision").text();
                assert_eq!(is_unread(record), id == end, "{id}");
                if id == root {
                    assert_eq!(said(record), expect(&[("root.txt", &["unknown 1-1"])]));
                }
            }
            run.says("gitregister: This clone is shallow: a range has only those of its commits that are here.\n");
            run.says("gitregister: this shallow clone does not have what 1 commit was made from, so its record has no files and 'patchNotRead'.\n");
            assert!(!run.err().contains("git show"), "{}", run.err());
            let out = clone.register_watched(&["stats"]).ok().out();
            let says = "This shallow clone does not have what 1 commit was made from, so its paths are not counted.\n";
            assert!(out.contains(says) && out.contains("  root.txt\n"), "{out}");
        }
        // The same root where nothing is cut.
        agent_link(&repo, &root, "codex:never");
        let (records, _) = export(&repo, &[&root]);
        assert_eq!(said(&records[0]), expect(&[("root.txt", &["unknown 1-1"])]));
    });
}

// REQ-QUERY-007, REQ-NFR-007, REQ-LEDGER-002, DECISIONS D97: exactly the commits whose lines are not here say so, however many they
// are, and no remote is asked for them.
#[test]
fn many_commits_without_their_lines() {
    // An older Git is refused in a partial clone.
    let sandbox = Sandbox::plain(None);
    let repo = quiet_with(&sandbox, "code", Format::Sha1);
    let mut stream = String::new();
    for at in 0..220 {
        let text = match at % 2 {
            0 => format!("{at} {}\n", "x".repeat(2_000)),
            _ => format!("{at} is short\n"),
        };
        stream += &format!(
            "commit refs/heads/many\ncommitter A <a@example.com> {} +0000\ndata 1\nx\nM 100644 inline d{at}/f\ndata {}\n{text}\n",
            COMMIT_AT + at,
            text.len()
        );
    }
    let args = ["fast-import", "--quiet"];
    let made = repo
        .env
        .git_at(&repo.dir, COMMIT_AT, &args, stream.as_bytes());
    made.ok();
    repo.git(&["checkout", "-q", "many"]);
    let options = ["--filter=blob:limit=1k", "--no-checkout"];
    let clone = sandbox.clone_of(&repo, "partial", &options);
    clone.register(&["init"]).ok();
    let ids = clone.git(&["rev-list", "HEAD"]);
    let links = ids.lines().map(|id| {
        let members = r#""kind":"agent","evidence":["env:codex"]"#;
        e2e::link_record(id, "codex:never", AT, members)
    });
    clone.record(&links.collect::<Vec<_>>());
    // Whoever asks the remote starts this program.
    let mark = sandbox.path("asked");
    let program = format!("touch '{}'; git-upload-pack", text(&mark));
    clone.git(&["config", "remote.origin.uploadpack", &program]);
    let (records, run) = export(&clone, &[]);
    let unread: Vec<bool> = records.iter().map(is_unread).collect();
    // The newest one first, which is short.
    let expected: Vec<bool> = (0..220).map(|at| at % 2 == 1).collect();
    assert_eq!(unread, expected);
    run.says("the lines of 110 commits could not be read here, so their records have no files and 'patchNotRead'. 'git show ");
    assert!(!run.err().contains("not asked"), "{}", run.err());
    assert!(!mark.exists());
    clone.git(&["cat-file", "-e", "HEAD~1:d218/f"]);
    assert!(mark.exists(), "the mark says nothing");

    // Where nothing can be read the asking ends: seven times for the first one among a hundred, and once for each other.
    let options = ["--filter=blob:none", "--no-checkout"];
    let clone = sandbox.clone_of(&repo, "nothing", &options);
    clone.register(&["init"]).ok();
    let links = ids.lines().map(|id| {
        let members = r#""kind":"agent","evidence":["env:codex"]"#;
        e2e::link_record(id, "codex:never", AT, members)
    });
    clone.record(&links.collect::<Vec<_>>());
    let (records, run) = export(&clone, &[]);
    assert_eq!(
        (
            records.len(),
            records.iter().filter(|one| is_unread(one)).count()
        ),
        (220, 220)
    );
    run.says("the lines of 194 commits could not be read here, so their records have no files and 'patchNotRead'. 'git show ");
    run.says("Git failed 200 times in a row and was not asked any more for the lines of 26 commits, so their records have no files and 'patchNotRead'.\n");
}

/// Two commits that sessions of the user worked on: one that `codex:one` and its sub-agents wrote and that Claude is linked to, and
/// one that is linked to `codex:one` alone.
fn with_a_private_session(sandbox: &Sandbox) -> Repo {
    let repo = history(sandbox, Format::Sha1);
    let id = delegate(sandbox, &repo);
    repo.record(&[e2e::link_record(
        &id,
        "claude-code:one",
        AT + 60,
        r#""kind":"assisted","evidence":["files:1"]"#,
    )]);
    repo
}

// REQ-QUERY-007, REQ-PRIV-004, DECISIONS D97, FORMATS §9: a session that is private here and those that it started are left out as if
// the clone did not have them; the command says how many. `allow` brings them back, and what a person at this clone reads
// does not change.
#[test]
fn a_private_session_is_not_exported() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = with_a_private_session(&sandbox);
        let others = || {
            let all = [
                &["stats"][..],
                &["stats", "--json"],
                &["why", "shared.txt:1"],
                &["why", "--json", "shared.txt:3"],
            ];
            all.map(|args| repo.register_watched(args).ok().out())
        };
        let (before, run) = export(&repo, &[]);
        let family = ["codex:one", "codex:sub", "codex:deep"];
        for key in family {
            run.says(key);
        }
        assert_eq!(before.len(), 4);
        let same = others();

        repo.register(&["private", "codex:one"]).ok();
        let (after, left) = export(&repo, &[]);
        for key in family {
            left.hides(key);
            left.hides(&session_id(key));
        }
        // The commit that takes a file away was linked to it alone.
        let revisions = |records: &[Json]| {
            let ids = records
                .iter()
                .map(|one| one.at("vcs").at("revision").text());
            ids.map(str::to_string).collect::<Vec<_>>()
        };
        let mut expected = revisions(&before);
        expected.remove(1);
        assert_eq!(revisions(&after), expected);
        let shared = &after[0];
        assert_eq!(
            said(shared),
            expect(&[(SHARED, &["unknown 1-1", "unknown 3-3", "unknown 5-5"])])
        );
        assert_eq!(shared.at("tool").at("name").text(), "claude-code");
        assert_eq!(before[0].get("tool"), None);
        let time = |record: &Json| record.at("timestamp").text().to_string();
        assert!(time(&before[0]) < time(shared), "{}", time(shared));
        let ours = shared.at("metadata").at("gitregister");
        assert_eq!(ours.keys(), ["version", "links"]);
        assert_eq!(ours.at("links").items().len(), 1);
        left.says(
            "gitregister: 3 sessions were left out, with their links: they are private here, or one that is started them. 'gitregister allow <session>' brings one back.\n",
        );
        assert_eq!(others(), same);

        repo.register(&["allow", "codex:one"]).ok();
        assert_eq!(export(&repo, &[]).1.out(), run.out());
        assert_eq!(others(), same);

        // One in the middle: what is above it stays, and what it started goes with it.
        repo.register(&["private", "codex:sub"]).ok();
        let (records, middle) = export(&repo, &[]);
        assert_eq!(revisions(&records), revisions(&before));
        for key in ["codex:sub", "codex:deep"] {
            middle.hides(key);
            middle.hides(&session_id(key));
        }
        middle.says("gitregister: 2 sessions were left out, ");
        // One that is allowed for itself is still one that a private session started, and its record would name that one.
        repo.register(&["allow", "codex:deep"]).ok();
        let (_, allowed) = export(&repo, &[]);
        assert_eq!(allowed.out(), middle.out());
        assert_eq!(allowed.err(), middle.err());
        // With a link of its own it needs no other to be named.
        agent_link(
            &repo,
            before[0].at("vcs").at("revision").text(),
            "codex:deep",
        );
        let (_, linked) = export(&repo, &[]);
        linked.says("codex:deep");
        linked.hides("codex:sub");
        linked.hides(&session_id("codex:sub"));
        linked.says("gitregister: 1 session was left out, with its links: it is private here, or one that is started it. ");
    });
}

// REQ-PRIV-004, REQ-NFR-009: a mark that cannot be read counts as private, as it does for `sync`.
#[test]
fn a_mark_that_cannot_be_read_is_one() {
    let sandbox = Sandbox::plain(None);
    let repo = with_a_private_session(&sandbox);
    let path = repo
        .register_dir()
        .join("state/sharing")
        .join(session_id("codex:one"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "nonsense").unwrap();
    let (_, run) = export(&repo, &[]);
    run.hides("codex:one");
    run.says("3 sessions were left out");
}

// REQ-PRIV-004, REQ-FORGE-002, DECISIONS D97: `export` and `forge comment` agree about who is private. The one difference is a session
// of mixed scope, or one below it, of which the user said nothing: it is exported, and the comment holds it back.
#[test]
fn export_and_the_comment_of_a_forge_hold_back_the_same() {
    const COUNT: usize = 7;
    let (mut shown, mut mixed, mut private) = (0, 0, 0);
    for seed in 1..=8 {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("code");
        let url = "https://github.com/group/project.git";
        repo.git(&["remote", "add", "origin", url]);
        repo.register(&["init"]).ok();
        let keys: Vec<String> = (0..COUNT).map(|one| format!("my-agent:s{one}")).collect();
        let mut above: Vec<Option<usize>> = Vec::new();
        let mut is_mixed = Vec::new();
        let mut links = Vec::new();
        let mut commits = Vec::new();
        for (one, key) in keys.iter().enumerate() {
            let parent = (one > 0 && !rng.one_in(4)).then(|| rng.below(one));
            // In half of the registers there is no such session, so the two have to say the same of all.
            let has_other_scope = seed % 2 == 0 && rng.one_in(4);
            let dir = match has_other_scope {
                true => Path::new("/usr/share"),
                false => &repo.dir,
            };
            let mut transcript = Transcript::new("my-agent", &format!("s{one}")).cwd(dir);
            if let Some(parent) = parent {
                transcript = transcript.header("parent", &format!("s{parent}"));
            }
            let file = transcript.prompt("x").save(&sandbox.path("t.jsonl"));
            repo.register(&["import", &file]).ok();
            let id = repo.commit_raw(&[(&format!("{one}.txt"), "x\n")], b"x");
            let members = r#""kind":"agent","evidence":["tool-commit"]"#;
            links.push(e2e::link_record(&id, key, AT, members));
            commits.push(id);
            above.push(parent);
            is_mixed.push(has_other_scope);
        }
        repo.record(&links);
        let mut is_marked = [false; COUNT];
        for (key, is_marked) in keys.iter().zip(&mut is_marked) {
            let mark = rng.below(5);
            *is_marked = mark == 0;
            if let Some(word) = ["private", "allow"].get(mark) {
                repo.register(&[word, key]).ok();
            }
        }
        let forge = Forge::new(&sandbox, Product::GitHub, "forge", &["gh"]);
        let commits: Vec<(&str, &str)> = commits.iter().map(|id| (id.as_str(), "")).collect();
        forge.open_request(7, &commits);
        let args = ["forge", "comment", "7", "--dry-run", "--json"];
        let path = forge.path();
        let comment = repo
            .env
            .register_with(&repo.dir, &args, &[("PATH", text(&path))]);
        let comment = comment.ok().json();
        let comment = comment.at("body").text();
        let (_, run) = export(&repo, &[]);
        for (one, key) in keys.iter().enumerate() {
            let id = session_id(key);
            let is_held = comment.contains(&format!("\n  - session `{}`\n", &id[..12]));
            let mut line = std::iter::successors(Some(one), |one| above[*one]);
            let can_differ = line.clone().any(|one| is_mixed[one]);
            let can_be_private = line.any(|one| is_marked[one]);
            match (run.out().contains(&id), is_held) {
                (true, false) => shown += 1,
                (false, true) if can_be_private => private += 1,
                (true, true) if can_differ => mixed += 1,
                differ => panic!("seed {seed}, {key}: {differ:?}\n{comment}"),
            }
        }
    }
    let counts = [shown, mixed, private];
    assert!(counts.iter().all(|count| *count > 4), "{counts:?}");
}

/// Numbers that are the same at every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % bound as u64) as usize
    }

    fn one_in(&mut self, bound: usize) -> bool {
        self.below(bound) == 0
    }
}

/// The sessions of a history that is made up: the key, the one that started it, and when it began. The first two began at once.
const MADE_UP: [(&str, Option<&str>, u64); 5] = [
    ("codex:s0", None, PROMPT_AT),
    ("claude-code:s1", None, PROMPT_AT),
    ("codex:s2", Some("s0"), PROMPT_AT + 60),
    ("codex:s3", Some("s2"), PROMPT_AT + 120),
    ("my-agent:s4", None, PROMPT_AT + 30),
];

/// A line of a transcript with a call that wrote these lines, or says so in a way that is no evidence, or not of all of them.
fn made_up_call(
    rng: &mut Rng,
    dir: &Path,
    path: &str,
    whole: &[String],
    lines: &[String],
    at: u64,
) -> String {
    let own = text(&dir.join(path)).to_string();
    let place = match rng.below(10) {
        0 => path.to_string(),
        1 => format!("/elsewhere/clone/{path}"),
        2 => text(&dir.join(".worktrees/x").join(path)).to_string(),
        // The path of another file, which is there or is not.
        3 => text(&dir.join("docs").join(path)).to_string(),
        _ => own.clone(),
    };
    let joined = |lines: &[String]| quote(&lines.join("\n"));
    let added: Vec<String> = lines.iter().map(|line| format!("+{line}")).collect();
    let half = &lines[..lines.len().div_ceil(2)];
    let other = quote(text(&dir.join("other.txt")));
    let place = quote(&place);
    let (args, files) = match rng.below(9) {
        0 => (format!(r#"{{"content":{}}}"#, joined(whole)), place),
        1 => (
            format!(
                r#"{{"changes":{{{place}:{{"type":"update","diff":{}}}}}}}"#,
                joined(&added)
            ),
            place,
        ),
        2 => (
            format!(
                r#"{{{other}:{{"content":"x"}},{place}:{{"content":{}}}}}"#,
                joined(lines)
            ),
            format!("{other},{place}"),
        ),
        3 => (
            format!(r#"{{"content":{}}}"#, joined(lines)),
            format!("{other},{place}"),
        ),
        4 => (
            format!(r#"{{"old_string":{},"new_string":"x"}}"#, joined(lines)),
            place,
        ),
        5 => (format!(r#"{{"content":{}}}"#, joined(half)), place),
        _ => (
            format!(r#"{{"old_string":"x","new_string":{}}}"#, joined(lines)),
            place,
        ),
    };
    let at = if rng.one_in(10) { at + 50 } else { at - 10 };
    let status = if rng.one_in(10) { "failure" } else { "success" };
    format!(
        r#"{{"kind":"tool","at":{at},"tool":{{"name":"Edit","args":{args},"status":"{status}"}},"files":[{files}]}}"#
    )
}

/// A history whose lines are of sessions and of a person, in every form that a call has, with links that were made and withdrawn as
/// it came.
fn made_up_history(sandbox: &Sandbox, repo: &Repo, rng: &mut Rng) {
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut calls: [Vec<String>; MADE_UP.len()] = Default::default();
    let mut records = Vec::new();
    let mut line = 0;
    for step in 1..=8 {
        let at = COMMIT_AT + 100 * step;
        let git = |args: &[&str]| repo.env.git_at(&repo.dir, at, args, b"").ok().out();
        let is_merge = rng.one_in(4);
        if is_merge {
            git(&["checkout", "-q", "-b", "side"]);
            repo.write(
                &format!("side{step}.txt"),
                &format!("a line beside the others {step}\n"),
            );
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", "Beside"]);
            git(&["checkout", "-q", "main"]);
        }
        let mut wrote = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let names = [
                "notes.txt",
                "docs/notes.txt",
                "src/deep/notes.txt",
                "app.txt",
            ];
            let path = names[rng.below(names.len())].to_string();
            let content = files.entry(path.clone()).or_default();
            if content.len() > 2 && rng.one_in(3) {
                content.remove(rng.below(content.len()));
            }
            let lines = (0..1 + rng.below(4)).map(|_| {
                line += 1;
                let end = if rng.one_in(8) { "\r" } else { "" };
                match rng.below(12) {
                    0 => format!("}}{end}"),
                    1 => String::new(),
                    2 => "a line that comes again and again".to_string(),
                    _ => format!("this is the line {line} of all{end}"),
                }
            });
            let lines: Vec<String> = lines.collect();
            let place = rng.below(content.len() + 1);
            content.splice(place..place, lines.iter().cloned());
            if !rng.one_in(5) {
                let session = rng.below(MADE_UP.len());
                let call = made_up_call(rng, &repo.dir, &path, content, &lines, at);
                calls[session].push(call);
                wrote.push(session);
            }
        }
        for (path, content) in &files {
            let end = if rng.one_in(6) { "" } else { "\n" };
            repo.write(path, &format!("{}{end}", content.join("\n")));
        }
        if rng.one_in(6) {
            let (from, to) = ("app.txt", format!("moved{step}.txt"));
            if let Some(content) = files.remove(from) {
                std::fs::rename(repo.dir.join(from), repo.dir.join(&to)).unwrap();
                files.insert(to, content);
            }
        }
        git(&["add", "-A"]);
        git(&["commit", "-q", "--allow-empty", "-m", "Work"]);
        if is_merge {
            git(&["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
            git(&["branch", "-q", "-d", "side"]);
        }
        let ids = repo.git(&["rev-list", "--first-parent", "--max-count=2", "HEAD"]);
        for id in ids.lines().take(1 + usize::from(is_merge)) {
            for (session, (key, _, _)) in MADE_UP.iter().enumerate() {
                let is_linked = match wrote.contains(&session) {
                    true => !rng.one_in(5),
                    false => rng.one_in(4),
                };
                if is_linked {
                    let provider = key.split(':').next().unwrap();
                    let members = format!(r#""kind":"agent","evidence":["env:{provider}"]"#);
                    records.push(e2e::link_record(id, key, AT, &members));
                }
                if rng.one_in(8) {
                    records.push(void_record(id, key, AT + 5));
                }
            }
        }
    }
    repo.record(&records);
    for ((key, parent, start), calls) in MADE_UP.iter().zip(calls) {
        // One of them has no transcript here now and then.
        if rng.one_in(12) {
            continue;
        }
        let (provider, name) = key.split_once(':').unwrap();
        let mut transcript = Transcript::new(provider, name).header("model", "m-1");
        if let Some(parent) = parent {
            transcript = transcript.header("parent", parent);
        }
        transcript = transcript.cwd(&repo.dir).line(&format!(
            r#"{{"kind":"prompt","at":{start},"text":{}}}"#,
            quote(PROMPT)
        ));
        for call in &calls {
            transcript = transcript.line(call);
        }
        let path = transcript.save(&sandbox.path(&format!("{name}.jsonl")));
        repo.register(&["import", &path]).ok();
    }
}

/// What `why` says of a line of a commit: the commit that has it from, and the session for `exact`.
fn why(repo: &Repo, id: &str, path: &str, line: u64) -> (String, Option<String>) {
    let place = format!("{path}:{line}");
    let out = repo.register(&["why", "--json", id, &place]).ok().out();
    let answer = Json::parse(&out).unwrap();
    let is_exact = answer.at("result").text() == "exact";
    let session = is_exact.then(|| answer.at("session").at("id").text().to_string());
    (answer.at("commit").at("id").text().to_string(), session)
}

// REQ-QUERY-007, REQ-PRIV-004, FORMATS §9: for histories that are made up. The ranges of a record are the lines that plain Git says
// the commit adds, each once, with the hash of these lines. A run of one line has the session that `why` names for it. A run of
// several is a session's only when `why` is sure of each line that is long enough, and names this session or a later one.
// Nothing of a session that is private here is in the output.
#[test]
fn a_record_says_what_why_says() {
    with_each_git(|git| {
        let (mut owned, mut nobody) = (0, 0);
        for seed in 1..=4 {
            let mut rng = Rng(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
            let sandbox = Sandbox::plain(git);
            let repo = quiet_with(&sandbox, "code", Format::Sha1);
            made_up_history(&sandbox, &repo, &mut rng);
            let listed = repo.git(&["rev-list", "HEAD"]);
            for id in listed.lines() {
                let (records, _) = export(&repo, &[&format!("{id}^!")]);
                let Some(record) = records.first() else {
                    continue;
                };
                let counts =
                    repo.git(&["diff-tree", "-r", "-M", "--numstat", &format!("{id}^"), id]);
                let counts = counts.lines().map(|line| line.split('\t').next().unwrap());
                let added: u64 = counts.map(|count| count.parse::<u64>().unwrap()).sum();
                let mut seen = 0;
                for file in record.at("files").items() {
                    let path = file.at("path").text();
                    let content = repo.git_run(&["cat-file", "blob", &format!("{id}:{path}")]);
                    let content = content.ok().out();
                    let lines: Vec<&str> = content.split_inclusive('\n').collect();
                    for one in file.at("conversations").items() {
                        let url = one.get("url").map(|url| url.text());
                        let owner = url.map(|url| url.rsplit(':').next().unwrap().to_string());
                        for range in one.at("ranges").items() {
                            let what = format!("seed {seed}, {id}, {path}, {range:?}");
                            let start = range.at("start_line").number();
                            let end = range.at("end_line").number();
                            seen += end + 1 - start;
                            let run = &lines[start as usize - 1..end as usize];
                            let hash = format!("sha256:{}", sha256::hex(run.concat().as_bytes()));
                            assert_eq!(range.at("content_hash").text(), hash, "{what}");
                            for (line, content) in (start..).zip(run) {
                                let is_long =
                                    content.split_whitespace().map(str::len).sum::<usize>() >= 12;
                                let (blamed, named) = why(&repo, id, path, line);
                                // Of equal lines Git can take another one for the new one.
                                if !is_long || blamed != id {
                                    continue;
                                }
                                match &owner {
                                    Some(_) => owned += 1,
                                    None => nobody += 1,
                                }
                                if start == end {
                                    assert_eq!(owner, named, "{what}");
                                } else if let Some(owner) = &owner {
                                    let order = |id: &str| {
                                        let mut all = MADE_UP.iter();
                                        let one = all.find(|(key, _, _)| session_id(key) == id);
                                        let (key, _, start) = one.unwrap();
                                        (*start, *key)
                                    };
                                    let named = named.unwrap_or_else(|| panic!("{what}"));
                                    assert!(order(&named) >= order(owner), "{what}");
                                }
                            }
                        }
                    }
                }
                assert_eq!(seen, added, "seed {seed}, {id}");
            }

            // Whichever session is private, and whatever hangs on it.
            let (key, _, _) = MADE_UP[rng.below(MADE_UP.len())];
            repo.register(&["private", key]).ok();
            for (other, parent, _) in MADE_UP {
                if parent.is_some() && other != key && rng.one_in(2) {
                    repo.register(&["allow", other]).ok();
                }
            }
            let (_, run) = export(&repo, &[]);
            run.hides(key).hides(&session_id(key));
        }
        assert!(owned > 30 && nobody > 30, "{owned} and {nobody}");
    });
}
