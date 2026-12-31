//! `gitregister serve`, written from ARCHITECTURE §5.12 without a look at its code.
//!
//! Every answer that a test asks for with `Viewer::send` is checked for the headers of every answer, and for the key,
//! which may be in none. Every page is read by a strict reader (`e2e::html`) and checked for scripts, handlers and
//! addresses that lead away. No message holds a key.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use e2e::html::{Page, value};
use e2e::viewer::{Answer, Request, encoded, files_with, masked, read_to_end};
use e2e::{
    Format, Json, Repo, Sandbox, Started, Transcript, Viewer, fake, link_record, session_id,
    void_record,
};

const SESSION: &str = "my-agent:run_1";
const AGENT: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
const AT: u64 = 1_766_430_000;
/// 1 MiB: what is shown of one entry at most.
const MIB: usize = 1 << 20;

// ---------------------------------------------------------------------------------------------------------- helpers

/// A page: 200, HTML, nothing in it that runs or loads, every link relative and under the key.
#[track_caller]
fn view(viewer: &Viewer, path: &str) -> Page {
    follow(viewer, &viewer.get_page(path).target)
}

/// The page behind a target that a link or a form of another page gave.
#[track_caller]
fn follow(viewer: &Viewer, target: &str) -> Page {
    let answer = viewer.send(&viewer.get(target));
    answer.is(200);
    let kind = answer.header("Content-Type").unwrap_or_default();
    assert!(kind.starts_with("text/html"), "a page of the type {kind:?}");
    let page = Page::read(&answer.text(), target);
    page.assert_inert(viewer.key());
    page
}

/// `session` as the path of its page.
fn session_path(session: &str) -> String {
    format!("view/session/{session}")
}

#[track_caller]
fn says(page: &Page, text: &str) {
    let all = page.text();
    let start: String = all.chars().take(3000).collect();
    assert!(
        all.contains(text),
        "the page does not say {text:?}: {}",
        masked(&start)
    );
}

#[track_caller]
fn hides(page: &Page, text: &str) {
    assert!(!page.text().contains(text), "the page says {text:?}");
}

/// The sample of these tests: a prompt, a commit, an edit, an answer with a number of tokens.
fn sample(repo: &Repo, session: &str) -> Transcript {
    Transcript::new("my-agent", session)
        .header("agent", "My-Agent")
        .header("model", "m-1")
        .cwd(&repo.dir)
        .prompt("Pick up issue 1.")
        .shell("git commit -m x", "[main 3f78685] x")
        .edit(&repo.dir.join("src/ein Näme.txt"))
        .line(r#"{"kind":"response","at":1767571230,"text":"All is done.","tokens":1234}"#)
}

#[track_caller]
fn import(sandbox: &Sandbox, repo: &Repo, transcript: &Transcript) {
    let file = transcript.save(&sandbox.path("transcript.jsonl"));
    repo.register(&["import", &file]).ok();
}

/// A link of a commit to a session, as an agent's hook observes it.
fn agent_link(commit: &str, session: &str) -> (String, Vec<u8>) {
    link_record(commit, session, AT, AGENT)
}

/// A repository with `count` commits on `main`, made by one run of Git, and their IDs, the oldest first. The subject
/// of the first is `Change 001`.
fn history(sandbox: &Sandbox, name: &str, count: usize) -> (Repo, Vec<String>) {
    let repo = sandbox.empty_repo(name, Format::Sha1);
    let mut stream = String::new();
    for n in 1..=count {
        let subject = format!("Change {n:03}");
        let at = AT + 60 * n as u64;
        stream.push_str(&format!(
            "commit refs/heads/main\nauthor Ada Example <ada@example.com> {at} +0000\ncommitter Ada Example <ada@example.com> {at} +0000\ndata {}\n{subject}\n",
            subject.len()
        ));
    }
    stream.push_str("done\n");
    repo.env
        .git_at(
            &repo.dir,
            AT,
            &["fast-import", "--quiet", "--done"],
            stream.as_bytes(),
        )
        .ok();
    repo.register(&["init"]).ok();
    let ids = repo
        .git(&["rev-list", "--reverse", "main"])
        .lines()
        .map(str::to_string)
        .collect();
    (repo, ids)
}

/// The first link of a page to another address whose query has `part`. (The number of an entry leads to its place on the
/// same page.)
#[track_caller]
fn link_with(page: &Page, part: &str) -> Option<String> {
    page.links().into_iter().find(|link| {
        if *link == page.at {
            return false;
        }
        link.split_once('?')
            .is_some_and(|(_, query)| query.split('&').any(|pair| pair == part))
    })
}

/// The phrases that `show` prints for the links of a commit: the last column of its lines.
fn phrases_of_show(repo: &Repo, commit: &str) -> Vec<String> {
    let run = repo.register(&["show", commit]);
    let mut phrases = Vec::new();
    let mut in_link = false;
    for line in run.ok().out().lines() {
        let words = line.trim_start();
        let indent = line.len() - words.len();
        in_link = words.starts_with("link ") || (in_link && indent > 8);
        if in_link {
            phrases.push(
                words
                    .rsplit("  ")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            );
        }
    }
    phrases
}

/// Writes a `commit` event as a hook does (FORMATS §6), without a hook, so that nothing drains it.
fn queue_event(repo: &Repo, commit: &str, n: u32) -> std::path::PathBuf {
    let dir = repo.register_dir().join("events");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{:020}-{:010}-{n:06}", AT * 1_000_000_000, 4242));
    let event = format!(
        r#"{{"at":{AT},"commit":"{commit}","markers":[],"t":"commit","v":1,"worktree":"{}"}}"#,
        e2e::text(&repo.dir)
    );
    std::fs::write(&path, event).unwrap();
    path
}

// ------------------------------------------------------------------------------------------------- 1. the three pages

// REQ-SERVE-001: a person would not see which commits have sessions, or see withdrawn links as if they counted.
#[test]
fn the_page_of_commits_lists_those_with_sessions() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    import(&sandbox, &repo, &sample(&repo, "run_1"));
    let first = repo.git(&["rev-parse", "HEAD~1"]);
    let second = repo.head();
    repo.git(&["branch", "fix/grün&more"]);
    let third = repo.commit("Third commit");
    let fourth = repo.commit("Fourth commit");
    repo.store().add_records(&[
        agent_link(&first, SESSION),
        agent_link(&first, "my-agent:other"),
        agent_link(&third, "my-agent:withdrawn"),
        void_record(&third, "my-agent:withdrawn", AT + 5),
        agent_link(&fourth, SESSION),
    ]);
    let viewer = Viewer::start(&repo);
    assert!(
        viewer.line.contains("read-only"),
        "{}",
        masked(&viewer.line)
    );

    let page = view(&viewer, "");
    assert_eq!(page.commits(), [&fourth, &first].map(String::as_str));
    for text in [
        "Fourth commit",
        "First commit",
        SESSION,
        "my-agent:other",
        "m-1",
        "never captured",
        "Pick up issue 1.",
    ] {
        says(&page, text);
    }
    for commit in [&fourth, &first] {
        for phrase in phrases_of_show(&repo, commit) {
            says(&page, &phrase);
        }
    }
    for text in ["Second commit", "Third commit", "my-agent:withdrawn"] {
        hides(&page, text);
    }
    // All commits, by the address and by the link that the page has.
    let all = [&fourth, &third, &second, &first].map(String::as_str);
    assert_eq!(view(&viewer, "?all=1").commits(), all);
    let link = link_with(&page, "all=1").expect("a link to all commits");
    let page = follow(&viewer, &link);
    assert_eq!(page.commits(), all);
    says(&page, "Second commit");
    hides(&page, "my-agent:withdrawn");

    // Another revision, by a name and by an ID.
    for name in [
        "fix/grün&more",
        &second,
        "HEAD~2",
        "refs/heads/fix/grün&more",
    ] {
        let rev = encoded(name);
        assert_eq!(
            view(&viewer, &format!("?rev={rev}")).commits(),
            [first.as_str()]
        );
        let page = view(&viewer, &format!("?all=1&rev={rev}"));
        assert_eq!(page.commits(), [&second, &first].map(String::as_str));
    }
    // An unknown key and an empty value change nothing.
    let page = view(&viewer, "?rev=&all=&after=&colour=red");
    assert_eq!(page.commits(), [&fourth, &first].map(String::as_str));
}

// REQ-SERVE-001: two sessions for one commit can be distinguished before opening either one.
#[test]
fn session_links_name_the_work_and_details_explain_the_link() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let head = repo.head();
    let sessions = [("one", "Find the bug."), ("two", "Fix it & add a test.")];
    for (name, prompt) in sessions {
        let log = Transcript::new("my-agent", name)
            .cwd(&repo.dir)
            .prompt(prompt)
            .response("Done.");
        import(&sandbox, &repo, &log);
        repo.register(&["link", "HEAD", &log.key()]).ok();
    }
    let viewer = Viewer::start(&repo);
    let home = viewer.get_page("").target;
    let masthead = |page: &Page| {
        says(page, "Local · Read-only");
        assert!(
            page.named_links()
                .iter()
                .any(|(name, target)| name == "gitregister" && target == &home),
            "no link back to the register"
        );
    };
    for path in ["", &format!("view/commit/{head}")] {
        let page = view(&viewer, path);
        masthead(&page);
        let sections = page.inside("section");
        assert_eq!(sections.len(), sessions.len());
        let links = page.named_links();
        let labels = |target: &str| {
            links
                .iter()
                .filter(|(_, href)| href == target)
                .map(|(label, _)| label.as_str())
                .collect::<Vec<_>>()
        };
        let disclosures = page.tags("details");
        assert_eq!(disclosures.len(), sessions.len());
        assert!(
            disclosures
                .iter()
                .all(|attrs| value(attrs, "open").is_none())
        );
        for (name, prompt) in sessions {
            let key = format!("my-agent:{name}");
            let id = session_id(&key);
            let target = viewer.get_page(&session_path(&id)).target;
            assert_eq!(labels(&target), [prompt]);
            assert!(
                sections
                    .iter()
                    .any(|s| s.contains(prompt) && s.contains(&key))
            );
            // No tool calls here, so only the other two counts open a filtered log.
            assert!(labels(&format!("{target}?kind=tool")).is_empty());
            for (kind, count, entry) in [
                ("prompt", "1 prompt", prompt),
                ("response", "1 response", "Done."),
            ] {
                let query = format!("{target}?kind={kind}");
                assert_eq!(labels(&query), [count]);
                let filtered = follow(&viewer, &query);
                assert_eq!(filtered.inside("article").len(), 1);
                assert!(log_of(&filtered).contains(entry));
            }
            assert_eq!(page.text().matches(prompt).count(), 1);
            assert_eq!(page.text().matches(&key).count(), 1);
            assert!(
                page.inside("details")
                    .iter()
                    .any(|text| text.contains(&key) && text.contains("linked by hand"))
            );
            let reader = follow(&viewer, &target);
            masthead(&reader);
            assert_eq!(reader.inside("h1"), [prompt]);
            assert_eq!(reader.commits(), [head.as_str()]);
            assert_eq!(reader.inside("summary"), ["Session details"]);
            assert_eq!(reader.tags("details").len(), 1);
            assert!(value(reader.tags("details")[0], "open").is_none());
            let details = reader.inside("details").remove(0);
            assert!(details.contains(&key) && details.contains(&id));
            assert!(details.contains(&repo.store().snapshot(&key).id));
            says(&reader, "Elapsed");
            says(&reader, "Done.");
        }
    }
}

// REQ-SERVE-001, REQ-NFR-008: a name that Git cannot resolve would show a wrong list, or be taken for an option.
#[test]
fn a_revision_that_is_none_is_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let viewer = Viewer::start(&repo);
    for name in no_revisions(&repo) {
        let answer = viewer.page(&format!("?rev={}", encoded(&name)));
        assert!(
            (400..500).contains(&answer.status),
            "{name:?}: {}",
            answer.shown()
        );
        answer.refused(answer.status).says("rev");
    }
    viewer.page("?rev=HEAD&rev=main").refused(400).says("rev");
    for path in ["?after=zz", "?all=1&after=HEAD", "?after=1&after=2"] {
        viewer.page(path).refused(400).says("after");
    }
}

// REQ-SERVE-001: "a `rev` that is a possible name and names no commit of this repository is 404" (ARCHITECTURE §5.12): the
// form of the value is right, and what was asked for is not there.
#[test]
fn a_revision_that_names_no_commit_is_not_there() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let viewer = Viewer::start(&repo);
    let blob = repo.git(&["rev-parse", "HEAD:readme.txt"]);
    let unknown = "f".repeat(40);
    for name in [
        "nope",
        "refs/heads/nope",
        "HEAD~99",
        "HEAD:readme.txt",
        &blob,
        &unknown,
    ] {
        for path in ["?rev=", "?all=1&rev="] {
            viewer
                .page(&format!("{path}{}", encoded(name)))
                .refused(404)
                .says("rev");
        }
    }
}

// REQ-SERVE-001, REQ-NFR-008: a name that begins as an option would be one for Git, or be told to the reader as a fault
// of the program. Such a `rev` is 404: "it is never given to Git and is no fault of gitregister" (ARCHITECTURE §5.12).
#[test]
fn a_revision_that_looks_like_an_option_is_no_revision() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let viewer = Viewer::start(&repo);
    let mut wrong = Vec::new();
    for name in [
        "--all",
        "--stdin",
        "--not",
        "-n1",
        "-",
        "--",
        "--output=x",
        "--exec=x",
        "--git-dir=x",
        "--end-of-options",
        "--branches",
        "--max-count=1",
        "--help",
    ] {
        let answer = viewer.page(&format!("?rev={}", encoded(name)));
        let kind = answer.header("Content-Type").unwrap_or_default();
        if answer.status != 404 || !kind.starts_with("text/plain") || !answer.text().contains("rev")
        {
            wrong.push(format!("{name}: {}", answer.shown()));
        }
    }
    assert!(!repo.dir.join("x").exists(), "a revision became an option");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Names that are no commit: unknown, a file, a blob, a range, a control character.
fn no_revisions(repo: &Repo) -> Vec<String> {
    let blob = repo.git(&["rev-parse", "HEAD:readme.txt"]);
    let names = [
        "nope",
        "HEAD:readme.txt",
        &blob,
        "HEAD~1..HEAD",
        "^HEAD",
        "\u{1}",
    ];
    names.map(str::to_string).to_vec()
}

// REQ-SERVE-001: the 51st commit could not be reached, or would be shown twice.
#[test]
fn the_page_of_commits_goes_on_after_fifty() {
    let sandbox = Sandbox::new();
    // Every sixth commit has no session.
    let (repo, ids) = history(&sandbox, "code", 130);
    let has_session = |n: usize| n % 6 != 5;
    let records: Vec<(String, Vec<u8>)> = ids
        .iter()
        .enumerate()
        .filter(|(n, _)| has_session(*n))
        .map(|(_, id)| agent_link(id, SESSION))
        .collect();
    repo.store().add_records(&records);
    let linked: Vec<String> = ids
        .iter()
        .enumerate()
        .filter(|(n, _)| has_session(*n))
        .map(|(_, id)| id.clone())
        .rev()
        .collect();
    let all: Vec<String> = ids.iter().rev().cloned().collect();
    let viewer = Viewer::start(&repo);
    // The page that the link to more leads to, and whether there is one.
    let next = |page: &Page| -> Option<String> {
        page.links()
            .into_iter()
            .find(|link| link.contains("after="))
    };
    // The pages of a list from its first on, each with the commits that it must show.
    let walk = |start: &str, expected: &[String]| {
        let mut page = view(&viewer, start);
        let mut pages = expected.chunks(50).peekable();
        while let Some(part) = pages.next() {
            assert_eq!(page.commits(), part, "a page of {start:?}");
            match (next(&page), pages.peek()) {
                (Some(link), Some(_)) => page = follow(&viewer, &link),
                (None, None) => {}
                (link, _) => panic!("{start:?}: is there a next page? {}", link.is_some()),
            }
        }
    };
    walk("", &linked);
    walk("?all=1", &all);
    // The next page is one of the same revision: 120 commits from the tenth on.
    walk(&format!("?all=1&rev={}", all[10]), &all[10..]);
    // A list of exactly fifty has no next page, one of fifty-one has.
    walk(&format!("?all=1&rev={}", ids[49]), &all[80..]);
    walk(&format!("?all=1&rev={}", ids[50]), &all[79..]);
    // Whatever the address is made by: the list goes on after the commit that it names.
    let page = view(&viewer, &format!("?after={}", linked[7]));
    assert_eq!(page.commits(), linked[8..58]);
}

// REQ-SERVE-001, REQ-LINK-006: a reviewer would not see why the tool says that a session made a commit, or would read
// more into it than what was observed.
#[test]
fn the_page_of_a_commit_has_each_session_with_its_evidence() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    import(&sandbox, &repo, &sample(&repo, "run_1"));
    import(&sandbox, &repo, &sample(&repo, "gone"));
    // A session whose entry is here and whose content is not, as after a fetch of the ledger alone.
    let gone = session_id("my-agent:gone");
    repo.store().git(&[
        "update-ref",
        "-d",
        &format!("refs/register/sessions/{}/{gone}", &gone[..2]),
    ]);
    let origin = repo.git(&["rev-parse", "HEAD~1"]);
    let (made, written) = (AT + 7 * 3600, AT + 86_400);
    let stream = format!(
        "commit refs/heads/main\nauthor Zoë \"Z\" & Co <zoe@example.com> {made} +0200\ncommitter Ada Example <ada@example.com> {written} +0000\ndata 43\nUse a &lt; b && <i>c</i>\n\nAnd a body here.\nfrom refs/heads/main^0\n\ndone\n"
    );
    repo.env
        .git_at(
            &repo.dir,
            AT,
            &["fast-import", "--quiet", "--done"],
            stream.as_bytes(),
        )
        .ok();
    let commit = repo.head();
    let link = |session: &str, members: &str| link_record(&commit, session, AT, members);
    repo.store().add_records(&[
        link(
            SESSION,
            r#""kind":"agent","evidence":["env:my-agent","files:2","tool-commit"]"#,
        ),
        link(
            "my-agent:gone",
            r#""kind":"assisted","evidence":["files:3"]"#,
        ),
        link(
            "my-agent:other",
            &format!(r#""kind":"rewritten","evidence":["rewrite:amend"],"origin":"{origin}""#),
        ),
        link(
            "my-agent:named",
            r#""kind":"derived","evidence":["trailer"]"#,
        ),
        link("my-agent:byhand", r#""kind":"manual","evidence":[]"#),
        link("my-agent:withdrawn", AGENT),
        void_record(&commit, "my-agent:withdrawn", AT + 5),
    ]);
    let viewer = Viewer::start(&repo);
    let page = view(&viewer, &format!("view/commit/{commit}"));
    for text in [
        "Use a &lt; b && <i>c</i>",
        "Zoë \"Z\" & Co",
        "2025-12-23",
        &commit,
        // The words of ARCHITECTURE §7.5: a heuristic, and named as one.
        "heuristic",
        "tool-commit",
        "a shell command of the session ran when the commit was made",
    ] {
        says(&page, text);
    }
    // The author's date is the one of the author, as `git show` has it, and not the day of the committer.
    hides(&page, "2025-12-24");
    hides(&page, "my-agent:withdrawn");
    let phrases = phrases_of_show(&repo, &commit);
    assert_eq!(phrases.len(), 7, "the lines of show: {phrases:?}");
    for phrase in &phrases {
        says(&page, phrase);
    }
    // Each session with its kind and the state of its transcript, and a link to its page.
    let sections = page.inside("section");
    assert_eq!(sections.len(), 5);
    let part = |session: &str| {
        sections
            .iter()
            .find(|part| part.contains(session))
            .unwrap_or_else(|| panic!("no {session}"))
    };
    for (session, kind, state) in [
        ("my-agent:run_1", "agent", "here"),
        ("my-agent:gone", "assisted", "not here"),
        ("my-agent:other", "rewritten", "never captured"),
        ("my-agent:named", "derived", "never captured"),
        ("my-agent:byhand", "manual", "never captured"),
    ] {
        let part = part(session);
        assert!(part.contains(kind), "{session} is not {kind}: {part}");
        assert!(part.contains(state), "{session} is not {state}: {part}");
        let id = session_id(session);
        let links: Vec<_> = page
            .links()
            .into_iter()
            .filter(|link| {
                link.ends_with(&format!("/{id}")) || link.ends_with(&format!("/{session}"))
            })
            .collect();
        assert_eq!(links.len(), 1, "one unfiltered link to {session}");
        says(&follow(&viewer, &links[0]), session);
        let counts = page
            .named_links()
            .into_iter()
            .filter(|(_, link)| link.starts_with(&format!("{}?kind=", links[0])))
            .collect::<Vec<_>>();
        if session == SESSION {
            assert_eq!(counts.len(), 3);
            let (_, tools) = counts
                .iter()
                .find(|(name, _)| name == "2 tool calls")
                .unwrap();
            assert!(tools.ends_with("?kind=tool"));
            assert_eq!(follow(&viewer, tools).inside("article").len(), 2);
        } else {
            assert!(counts.is_empty(), "an unavailable session has filter links");
        }
    }
    assert!(!part(SESSION).contains("not here"));
    // Missing captures must be distinguishable without opening the evidence.
    for details in page.inside("details") {
        assert!(!details.contains("not here") && !details.contains("never captured"));
    }
    assert_eq!(page.text().matches("Pick up issue 1.").count(), 1);
    // A commit without a session is a page too, and another name than a whole ID is none.
    let page = view(&viewer, &format!("view/commit/{origin}"));
    says(&page, "First commit");
    hides(&page, "my-agent:");
    for name in ["HEAD", "main", &commit[..12], &"0".repeat(41)] {
        viewer.page(&format!("view/commit/{name}")).refused(404);
    }
    // A link can name a commit that this clone does not have, so a whole ID is a page that says so.
    let page = view(&viewer, &format!("view/commit/{}", "f".repeat(40)));
    says(&page, "not in this clone");
}

// REQ-SERVE-001: a person would not learn what the register knows of a session, or could not read it.
#[test]
fn the_page_of_a_session_has_its_facts_and_its_log() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    import(&sandbox, &repo, &sample(&repo, "run_1"));
    let (first, second) = (repo.git(&["rev-parse", "HEAD~1"]), repo.head());
    repo.store()
        .add_records(&[agent_link(&first, SESSION), agent_link(&second, SESSION)]);
    let snapshot = repo.store().snapshot(SESSION).id;
    let viewer = Viewer::start(&repo);
    let id = session_id(SESSION);
    let encoded_key = encoded(SESSION);
    for name in [SESSION, &id, &encoded_key] {
        let page = view(&viewer, &session_path(name));
        for text in [
            SESSION,
            &id,
            "My-Agent",
            "m-1",
            "2026-01-05 00:00:00",
            "2026-01-05 00:00:30",
            &snapshot,
            // The log.
            "Pick up issue 1.",
            r#"{"command":"git commit -m x"}"#,
            "[main 3f78685] x",
            "src/ein Näme.txt",
            "All is done.",
        ] {
            says(&page, text);
        }
        let text = page.text();
        assert!(
            text.contains("1234") || text.contains("1,234"),
            "no count of the tokens"
        );
        assert_eq!(
            page.commits().iter().collect::<BTreeSet<_>>(),
            [&first, &second].into()
        );
        // The facts come first, then the entries in their order.
        let at = |needle: &str| text.find(needle).unwrap();
        assert!(at(&snapshot) < at("Bash"));
        assert!(at("Bash") < at("src/ein Näme.txt"));
        assert!(at("src/ein Näme.txt") < at("All is done."));
        // The filter and the search are one form.
        let forms = page.forms();
        assert_eq!(forms.len(), 1, "one form");
        let kinds: Vec<&str> = forms[0]
            .fields
            .iter()
            .filter(|field| field.name == "kind")
            .map(|field| field.value.as_str())
            .collect();
        assert_eq!(kinds, ["prompt", "tool", "response"]);
        let find = forms[0].fields.iter().find(|field| field.name == "find");
        let find = find.expect("a field for the search");
        assert_eq!(value(&find.attributes, "maxlength"), Some("200"));
    }
    for name in ["my-agent:none", "f", &"0".repeat(64)] {
        viewer.page(&session_path(name)).refused(404);
    }
}

// REQ-SERVE-001, REQ-NFR-009: a session whose content is not in this clone would look like one without entries, or the
// server would fetch it.
#[test]
fn a_session_without_its_transcript_says_so() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    import(&sandbox, &repo, &sample(&repo, "run_1"));
    let id = session_id(SESSION);
    repo.store().git(&[
        "update-ref",
        "-d",
        &format!("refs/register/sessions/{}/{id}", &id[..2]),
    ]);
    repo.store().add_records(&[
        agent_link(&repo.head(), SESSION),
        agent_link(&repo.head(), "my-agent:other"),
    ]);
    let viewer = Viewer::start(&repo);
    let page = view(&viewer, &session_path(SESSION));
    for text in [SESSION, &id, "2026-01-05 00:00:00", "not here"] {
        says(&page, text);
    }
    hides(&page, "All is done.");
    assert_eq!(page.commits(), [repo.head()]);
    let page = view(&viewer, &session_path("my-agent:other"));
    says(&page, "never captured");
    assert_eq!(page.commits(), [repo.head()]);
    // The command that gets it, for the one that a remote may have.
    let page = view(&viewer, &session_path(SESSION));
    says(&page, "transcript --fetch");
}

// REQ-SERVE-001: a person would take a page for complete while events wait, or the server would record them.
#[test]
fn a_page_says_how_many_events_wait() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.store()
        .add_records(&[agent_link(&repo.head(), SESSION)]);
    let viewer = Viewer::start(&repo);
    let commit = format!("view/commit/{}", repo.head());
    let paths = ["", "?all=1", &commit, &session_path(SESSION)];
    for path in paths {
        let text = view(&viewer, path).text();
        assert!(
            !text.contains("wait"),
            "nothing waits, and {path:?} says so"
        );
    }
    let events: Vec<_> = (0..3)
        .map(|n| queue_event(&repo, &repo.head(), n))
        .collect();
    for path in paths {
        let page = view(&viewer, path);
        let sentence = page
            .texts()
            .into_iter()
            .find(|text| text.contains("wait"))
            .unwrap_or_else(|| panic!("{path:?} does not say that events wait"));
        assert!(sentence.contains('3'), "how many wait? {sentence}");
    }
    assert!(
        events.iter().all(|event| event.is_file()),
        "the server drained the queue"
    );
}

// REQ-SERVE-001, REQ-STORE-003: the viewer would work in one kind of repository only.
#[test]
fn the_viewer_works_with_sha_256_and_from_a_directory_below() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo_with("wide", Format::Sha256);
    repo.register(&["init"]).ok();
    import(&sandbox, &repo, &sample(&repo, "run_1"));
    let commit = repo.head();
    repo.store().add_records(&[agent_link(&commit, SESSION)]);
    // The program under its second name, and not `git register`: Git would start it as a child of its own, which the guard
    // does not know and would leave running.
    let program = repo.env.bin().join("git-register");
    let mut command = repo.env.command(program, &repo.dir.join("src"));
    command.args(["serve", "--port", "0"]);
    let viewer = Viewer::run(command);
    assert_eq!(view(&viewer, "").commits(), [commit.as_str()]);
    says(&view(&viewer, &format!("view/commit/{commit}")), SESSION);
    says(&view(&viewer, &session_path(SESSION)), "All is done.");
    let expected = format!(
        r#"{{"commits":[{{"sha":"{commit}","sessions":[{{"client_ref":"{SESSION}"}}]}}]}}"#
    );
    // 500 IDs of 64 digits fit into the limit of a body.
    let others: Vec<String> = (0..499).map(|n| format!("{n:064x}")).collect();
    let mut asked: Vec<&str> = others.iter().map(String::as_str).collect();
    asked.push(&commit);
    let answer = viewer.lookup(&asked);
    assert_eq!(answer.is(200).json(), Json::parse(&expected).unwrap());
    // The guard ends the server itself, and nothing that it started lives on.
    let port = viewer.port;
    drop(viewer);
    assert!(
        TcpStream::connect(("127.0.0.1", port)).is_err(),
        "a server is left running"
    );
}

// REQ-SERVE-001: a repository in which nothing was recorded yet would be an error, or a blank page.
#[test]
fn a_register_with_nothing_in_it_is_a_page() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let viewer = Viewer::start(&repo);
    let page = view(&viewer, "");
    assert!(page.commits().is_empty());
    assert!(!page.text().is_empty());
    assert_eq!(view(&viewer, "?all=1").commits().len(), 2);
    // A repository without a commit.
    let empty = sandbox.empty_repo("empty", Format::Sha1);
    empty.register(&["init"]).ok();
    let viewer = Viewer::start(&empty);
    assert!(view(&viewer, "").commits().is_empty());
}

// --------------------------------------------------------------------------------------- 2. filter, search and pages

/// What one entry of the long transcript is: its kind, its marker (a word that no other entry has) and how often it
/// holds the word that is searched.
struct Entry {
    kind: &'static str,
    marker: String,
    needles: usize,
}

/// 450 entries, in turn a prompt, a tool call and a response. Every seventh holds the searched word, every 49th twice,
/// in different cases.
fn long_transcript(repo: &Repo) -> (Transcript, Vec<Entry>) {
    let mut transcript = Transcript::new("my-agent", "run_1").cwd(&repo.dir);
    let mut entries = Vec::new();
    for n in 0..450 {
        let marker = format!("entry{n:04}x");
        let (words, needles) = match n {
            n if n % 49 == 0 => ("a Needle and a NEEDLE", 2),
            n if n % 7 == 0 => ("one needle", 1),
            _ => ("nothing here", 0),
        };
        let kind = ["prompt", "tool", "response"][n % 3];
        transcript = match kind {
            "prompt" => transcript.prompt(&format!("{marker} {words}")),
            "tool" => transcript.shell(&format!("run {marker}"), words),
            _ => transcript.response(&format!("{marker} {words}")),
        };
        entries.push(Entry {
            kind,
            marker,
            needles,
        });
    }
    (transcript, entries)
}

/// The markers of the entries on a page, in their order.
fn markers(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (at, _) in text.match_indices("entry") {
        let Some(word) = text.get(at..at + 10) else {
            continue;
        };
        if word.ends_with('x') && !found.iter().any(|other| other == word) {
            found.push(word.to_string());
        }
    }
    found
}

/// The log of a page: what stands below the form.
fn log_of(page: &Page) -> String {
    let form = page
        .pieces
        .iter()
        .position(|piece| *piece == e2e::html::Piece::Close("form".to_string()))
        .expect("a form");
    let mut rest = page.clone();
    rest.pieces.drain(..=form);
    rest.text()
}

/// The place of the active match among the marks of a page: the one mark that differs from the others.
#[track_caller]
fn active_mark(page: &Page) -> usize {
    let marks = page.tags("mark");
    let is_like = |n: usize| marks.iter().filter(|mark| **mark == marks[n]).count();
    let alone: Vec<usize> = (0..marks.len()).filter(|n| is_like(*n) == 1).collect();
    assert_eq!(alone.len(), 1, "one mark that differs, of {}", marks.len());
    alone[0]
}

// REQ-SERVE-001: entries of a long session would be missing or stand twice, or the filter would hide the wrong ones.
#[test]
fn a_long_log_has_pages_and_a_filter() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let (transcript, entries) = long_transcript(&repo);
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let of_kinds = |kinds: &[&str]| -> Vec<String> {
        entries
            .iter()
            .filter(|entry| kinds.is_empty() || kinds.contains(&entry.kind))
            .map(|entry| entry.marker.clone())
            .collect()
    };
    let session = session_path(SESSION);
    // The title of the session is its first prompt, so the log is looked at from its form on.
    let on_page = |query: &str| markers(&log_of(&view(&viewer, &format!("{session}?{query}"))));
    for kinds in [
        &[][..],
        &["prompt"],
        &["tool"],
        &["response"],
        &["prompt", "tool"],
        &["tool", "response"],
        &["prompt", "tool", "response"],
    ] {
        let query: String = kinds.iter().map(|kind| format!("kind={kind}&")).collect();
        let expected = of_kinds(kinds);
        let pages: Vec<&[String]> = expected.chunks(200).collect();
        for (n, part) in pages.iter().enumerate() {
            assert_eq!(
                on_page(&format!("{query}page={}", n + 1)),
                *part,
                "{kinds:?}"
            );
        }
        assert_eq!(on_page(&query), pages[0], "{kinds:?} without a page");
        // Past the end the last page is shown.
        let last = pages[pages.len() - 1];
        for n in [pages.len() + 1, 4_000_000_000] {
            assert_eq!(on_page(&format!("{query}page={n}")), last, "{kinds:?}");
        }
        // The same entries as the command shows.
        if let [kind] = kinds {
            let run = repo.register(&["transcript", SESSION, "--kind", kind]);
            let text = run.ok().out();
            let log = text.split_once("\n\n").map_or("", |(_, log)| log);
            assert_eq!(markers(log), expected);
        }
    }
    // From page to page by the links, with the kinds kept.
    let page = view(&viewer, &format!("{session}?kind=prompt&kind=tool"));
    let next = link_with(&page, "page=2").expect("a link to the second page");
    let page = follow(&viewer, &next);
    assert_eq!(
        markers(&log_of(&page)),
        of_kinds(&["prompt", "tool"])[200..]
    );
    let before = page.links().into_iter().any(|link| {
        link.contains("/view/session/") && link.contains("kind=tool") && !link.contains("page=2")
    });
    assert!(before, "no link to the page before");
    // The form keeps what it was sent with, and changes what is changed in it.
    let form = &page.forms()[0];
    let checked: Vec<&str> = form
        .fields
        .iter()
        .filter(|field| field.name == "kind" && field.is_sent)
        .map(|field| field.value.as_str())
        .collect();
    assert_eq!(checked, ["prompt", "tool"]);
    let page = follow(&viewer, &form.target(&[("kind", &["response"])]));
    assert_eq!(markers(&log_of(&page)), of_kinds(&["response"]));
    // The facts at the top stay those of the whole session.
    let whole = view(&viewer, &session);
    assert!(!whole.inside("dl").is_empty());
    assert_eq!(page.inside("dl"), whole.inside("dl"));
    says(&whole, "450");
    // What cannot be used is refused by the name of its key; an empty value and an unknown key are not there.
    for (query, key) in [
        ("page=0", "page"),
        ("page=x", "page"),
        ("page=-1", "page"),
        ("page=1&page=2", "page"),
        ("kind=answer", "kind"),
        ("kind=prompt&kind=x", "kind"),
        ("kind=Prompt", "kind"),
        ("at=0", "at"),
        ("find=x&at=y", "at"),
        ("find=a&at=1&at=2", "at"),
        ("find=a&find=b", "find"),
    ] {
        let answer = viewer.page(&format!("{session}?{query}"));
        answer.refused(400).says(key);
    }
    assert_eq!(
        on_page("kind=&page=&find=&at=&colour=red"),
        of_kinds(&[])[..200]
    );
}

// REQ-SERVE-001: a person who searches a long session would miss matches, see a wrong count, or land on another page.
#[test]
fn the_search_counts_marks_and_finds_the_page() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let (transcript, entries) = long_transcript(&repo);
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let session = session_path(SESSION);
    for (kinds, places) in [
        (&["prompt", "tool", "response"][..], [1, 2, 3, 31, 40, 1000]),
        (&["prompt"], [1, 2, 3, 12, 20, 1000]),
        (&["prompt", "tool"], [1, 2, 3, 40, 45, 1000]),
        (&["tool"], [1, 2, 3, 4, 12, 1000]),
    ] {
        // The expected matches: for each the page that holds it, and its place among the matches of that page.
        let shown: Vec<&Entry> = entries.iter().filter(|e| kinds.contains(&e.kind)).collect();
        let mut matches: Vec<(usize, usize)> = Vec::new();
        for (page, part) in shown.chunks(200).enumerate() {
            let count: usize = part.iter().map(|entry| entry.needles).sum();
            matches.extend((0..count).map(|place| (page, place)));
        }
        let all = matches.len();
        let kinds: String = kinds.iter().map(|kind| format!("&kind={kind}")).collect();
        for at in places {
            // Past the last match the last one is shown.
            let place = at.min(all);
            let (on, among) = matches[place - 1];
            // The page that is named does not count beside a match.
            let page = view(
                &viewer,
                &format!("{session}?find=nEEdle&at={at}&page=1{kinds}"),
            );
            says(&page, &format!("{place} of {all}"));
            let part: Vec<String> = shown
                .chunks(200)
                .nth(on)
                .unwrap()
                .iter()
                .map(|entry| entry.marker.clone())
                .collect();
            assert_eq!(markers(&log_of(&page)), part, "match {at}{kinds}");
            let marks = page.inside("mark");
            let expected = matches.iter().filter(|(page, _)| *page == on).count();
            assert_eq!(
                marks.len(),
                expected,
                "marks on the page of match {at}{kinds}"
            );
            assert!(marks.iter().all(|mark| mark.eq_ignore_ascii_case("needle")));
            assert_eq!(
                active_mark(&page),
                among,
                "the active one of match {at}{kinds}"
            );
            // The match before and the one after.
            let leads_to = |n: usize| link_with(&page, &format!("at={n}"));
            for near in [place.wrapping_sub(1), place + 1] {
                if (1..=all).contains(&near) {
                    let link = leads_to(near).unwrap_or_else(|| panic!("no link to {near}"));
                    says(&follow(&viewer, &link), &format!("{near} of {all}"));
                }
            }
            assert!(leads_to(0).is_none(), "a link before the first match");
        }
        // Without a place the first match is the active one.
        let page = view(&viewer, &format!("{session}?find=needle{kinds}"));
        says(&page, &format!("1 of {all}"));
    }
    // By the form, as a person does it: another kind and another word.
    let page = view(&viewer, &session);
    let target = page.forms()[0].target(&[("find", &["entry0402X"]), ("kind", &["prompt"])]);
    let page = follow(&viewer, &target);
    says(&page, "1 of 1");
    assert_eq!(page.inside("mark"), ["entry0402x"]);
    let form = &page.forms()[0];
    let find = form.fields.iter().find(|field| field.name == "find");
    assert_eq!(find.unwrap().value, "entry0402X");
    // The same word where the filter leaves it out, and a word that is nowhere.
    for query in [
        "find=entry0402x&kind=tool",
        "find=zebra",
        "find=needle&kind=tool&at=1&find=",
    ] {
        if query.ends_with("find=") {
            // An empty value counts as absent, so `find` stands there once.
            says(&view(&viewer, &format!("{session}?{query}")), "1 of ");
            continue;
        }
        let page = view(&viewer, &format!("{session}?{query}"));
        assert!(page.tags("mark").is_empty(), "a mark for {query}");
        let text = page.text().to_lowercase();
        assert!(
            text.contains("no match") || text.contains("0 of 0") || text.contains("nothing"),
            "the page does not say that nothing was found: {query}"
        );
        assert!(link_with(&page, "at=1").is_none());
    }
}

// REQ-SERVE-001, REQ-NFR-008: a search would be taken for a pattern, or would lose the characters that an address
// writes in its own way.
#[test]
fn a_search_is_text_and_never_a_pattern() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let text = "a.c abc A.C 100% 1+1=2 x&y=z <b> \"q\" 'r' Größe GRÖSSE größe a\\b #1 ;? \u{1f980} end\u{1b}[31m";
    let transcript = Transcript::new("my-agent", "run_1").response(text);
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let form = view(&viewer, &session_path(SESSION)).forms().remove(0);
    for (find, marks) in [
        ("a.c", &["a.c", "A.C"][..]),
        (".*", &[]),
        ("[a]", &[]),
        ("100%", &["100%"]),
        ("%31", &[]),
        ("1+1=2", &["1+1=2"]),
        ("x&y=z", &["x&y=z"]),
        ("<b>", &["<b>"]),
        ("&lt;", &[]),
        ("\"Q\" 'R'", &["\"q\" 'r'"]),
        // Without case for ASCII only.
        ("größe", &["größe"]),
        ("GRößE", &["größe"]),
        ("a\\b", &["a\\b"]),
        ("#1 ;?", &["#1 ;?"]),
        ("\u{1f980}", &["\u{1f980}"]),
        // A character that is shown as an escape is found as it is shown.
        ("\\u{1b}[31m", &["\\u{1b}[31m"]),
        (" ", &[" "; 16]),
    ] {
        let page = follow(&viewer, &form.target(&[("find", &[find])]));
        let expected = match find {
            // "Größe" differs from "größe" in the case of an ASCII letter alone.
            "größe" | "GRößE" => &["Größe", "größe"][..],
            _ => marks,
        };
        assert_eq!(page.inside("mark"), expected, "the search for {find:?}");
        let again = page.forms().remove(0);
        let field = again.fields.iter().find(|field| field.name == "find");
        assert_eq!(field.unwrap().value, find, "the field after the search");
    }
    // At most 200 characters, not bytes.
    let session = session_path(SESSION);
    for c in ["x", "ü", "\u{1f980}"] {
        let page = view(
            &viewer,
            &format!("{session}?find={}", encoded(&c.repeat(200))),
        );
        assert!(page.tags("mark").is_empty());
        let answer = viewer.page(&format!("{session}?find={}", encoded(&c.repeat(201))));
        answer.refused(400).says("find");
    }
    // A character that the page shows as an escape can match nothing, and the sentence says what to type.
    for c in ["\u{1b}", "\u{202e}", "\u{200b}", "\0"] {
        let answer = viewer.page(&format!("{session}?find=a{}", encoded(c)));
        answer.refused(400).says("find").says("escape");
    }
    // Bytes that are no text.
    viewer.page(&format!("{session}?find=%ff")).refused(400);
}

// REQ-SERVE-001: a search with very many matches would take the server's time, or a page would show marks that the
// count does not know.
#[test]
fn the_search_stops_at_ten_thousand_matches_and_says_so() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    // Page 1 has 8,000 matches, page 2 has 4,000, page 3 has 10 in its first entry.
    let mut transcript = Transcript::new("my-agent", "run_1");
    for n in 0..410 {
        transcript = transcript.response(&match n {
            0..200 => "zz ".repeat(40),
            200..400 => "zz ".repeat(20),
            400 => "zz ".repeat(10),
            _ => "quiet".to_string(),
        });
    }
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let session = session_path(SESSION);
    let count = |page: &Page, n: &str| {
        let text = page.text().replace(',', "");
        assert!(
            text.contains(&format!("{n} of 10000")),
            "no count of 10,000"
        );
        assert!(text.contains("more"), "it does not say that there are more");
        assert!(text.contains("narrow"), "it does not say what to do");
    };
    let page = view(&viewer, &format!("{session}?find=zz&at=1"));
    count(&page, "1");
    assert_eq!(page.tags("mark").len(), 8000);
    for at in [10_000, 10_001, 12_005] {
        let page = view(&viewer, &format!("{session}?find=zz&at={at}"));
        count(&page, "10000");
        assert_eq!(page.tags("mark").len(), 2000, "marks beside match {at}");
        assert_eq!(active_mark(&page), 1999);
        let after = link_with(&page, "at=10001");
        assert!(after.is_none(), "a link to a match that is none");
    }
    // A page after the cut has none.
    let page = view(&viewer, &format!("{session}?find=zz&page=3"));
    assert!(log_of(&page).contains("quiet"), "not the third page");
    assert!(page.tags("mark").is_empty(), "marks that are not counted");
    let text = page.text().replace(',', "");
    assert!(text.contains("10000") && text.contains("more"));
}

// REQ-SERVE-001, REQ-NFR-008: a session of 10 MB would make a page that no browser opens, or a part of it would be left
// out without a word.
#[test]
fn a_large_transcript_is_shown_in_parts_that_are_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let block = |word: &str, bytes: usize| -> String {
        let mut text = format!("{word} ");
        text.push_str(&"lorem ipsum ".repeat(bytes / 12 + 1));
        text.truncate(bytes);
        text
    };
    let k900 = 900 * 1024;
    let cut = MIB + 524_288;
    // A character of two bytes lies across the limit: it is left out whole.
    let wide = format!("wide {}", "ü".repeat(MIB / 2 + 100));
    let mut long = block("long", cut - 8);
    long.push_str(" hidden!");
    let mut transcript = Transcript::new("my-agent", "run_1")
        .response(&block("first", k900))
        .response(&block("second", k900))
        .response(&block("third", k900))
        .prompt(&long)
        .prompt(&wide)
        .response("small words");
    for n in 0..6 {
        transcript = transcript.response(&block(&format!("more{n}"), k900));
    }
    assert!(transcript.text().len() > 10 * MIB);
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let session = session_path(SESSION);
    let shown = |page: &Page| -> Vec<String> {
        page.inside("pre")
            .iter()
            .map(|text| {
                text.trim_start()
                    .chars()
                    .take_while(|c| *c != ' ')
                    .collect()
            })
            .collect()
    };
    // At most 2 MiB of text on a page.
    let page = view(&viewer, &session);
    assert_eq!(shown(&page), ["first", "second"]);
    let page = follow(&viewer, &link_with(&page, "page=2").expect("a second page"));
    assert_eq!(shown(&page), ["third", "long"]);
    let texts = page.inside("pre");
    assert_eq!(texts[1].trim_start(), &long[..MIB], "1 MiB of the entry");
    let text = page.text().replace([',', '\u{a0}'], "");
    assert!(text.contains("524288"), "the bytes that are left out");
    assert!(text.contains(&format!("register transcript {SESSION}")));
    let page = view(&viewer, &format!("{session}?page=3"));
    let texts = page.inside("pre");
    assert_eq!(
        texts[0].trim_start(),
        format!("wide {}", "ü".repeat((MIB - 5) / 2))
    );
    let left_out = wide.len() - (MIB - 1);
    let text = page.text().replace([',', '\u{a0}'], "");
    assert!(
        text.contains(&left_out.to_string()),
        "the bytes that are left out"
    );
    // Every page keeps the bound, and together they have every entry once.
    let entries = transcript.text().lines().count() - 1;
    let (mut n, mut seen) = (1, 0);
    loop {
        let page = view(&viewer, &format!("{session}?page={n}"));
        let texts = page.inside("pre");
        assert!(texts.len() <= 200, "{} entries on page {n}", texts.len());
        let bytes: usize = texts.iter().map(String::len).sum();
        assert!(bytes <= 2 * MIB + 1024, "{bytes} bytes of text on page {n}");
        seen += texts.len();
        n += 1;
        if link_with(&page, &format!("page={n}")).is_none() {
            break;
        }
    }
    assert_eq!(seen, entries, "the entries of all pages");
    // A search does not look at what is left out, and says that two entries were searched in part.
    let page = view(&viewer, &format!("{session}?find=hidden!"));
    assert!(page.tags("mark").is_empty());
    let text = page.text();
    assert!(
        text.contains("2 entries"),
        "no word that two entries were searched in part"
    );
}

// ----------------------------------------------------------------------------------------------- 3. hostile content

// REQ-SERVE-003, REQ-NFR-008: a text that somebody wrote into a transcript, a commit or an address would run in the
// browser of the reader, load something, or hide a part of the page.
#[test]
fn hostile_text_stays_text() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let hostile = [
        "<script>alert(1)</script>",
        "</pre></article><img src=x onerror=alert(2)>",
        "</style></title><svg onload=alert(3)>",
        "<a href=\"javascript:alert(4)\">click</a> javascript:alert(5)",
        "\"><iframe src=//evil.example/></iframe>",
        "' onmouseover='alert(6)",
        "<!-- --><base href=http://evil.example/>",
        "&lt;script&gt; &#60;b&#62;",
        "<meta http-equiv=refresh content=0;url=http://evil.example/>",
        "]]>--><mark id=match>",
    ];
    let hidden = "a\u{1b}[2Jb\u{7}c\u{202e}d\u{200b}e\u{9b}f\u{e0041}g";
    let hidden_shown = r"a\u{1b}[2Jb\u{7}c\u{202e}d\u{200b}e\u{9b}f\u{e0041}g";
    let all = hostile.join(" ");
    let quoted = |text: &str| e2e::json::quote(text);
    let transcript = Transcript::new("my-agent", "run_1")
        .header("agent", hostile[0])
        .header("model", hostile[1])
        .cwd(&repo.dir)
        .prompt(&all)
        .prompt(hidden)
        .line(&format!(
            r#"{{"kind":"tool","at":1767571300,"tool":{{"name":{},"args":{{{}:{}}},"summary":{},"result":{},"status":"success"}},"files":[{}]}}"#,
            quoted(hostile[2]),
            quoted(hostile[4]),
            quoted(&all),
            quoted(hostile[5]),
            quoted(&all),
            quoted(&format!("{}/{}", e2e::text(&repo.dir), hostile[9])),
        ))
        .response(&all);
    import(&sandbox, &repo, &transcript);
    let commit = repo.commit(&hostile.join(" "));
    repo.store().add_records(&[agent_link(&commit, SESSION)]);
    let viewer = Viewer::start(&repo);
    let session = session_path(SESSION);
    let find = |text: &str| format!("{session}?find={}", encoded(text));
    let mut paths = vec![
        String::new(),
        "?all=1".to_string(),
        format!("view/commit/{commit}"),
        session.clone(),
        find("alert"),
        find("mark"),
        format!("{session}?colour=%3Cscript%3Ealert(7)%3C/script%3E"),
    ];
    paths.extend(hostile.iter().map(|text| find(text)));
    for path in &paths {
        // The strict reader and `assert_inert` see every tag, attribute and address of the page.
        view(&viewer, path);
        let raw = viewer.page(path).text().to_lowercase();
        for tag in ["<script", "<img", "<svg", "<iframe", "<base", "<style"] {
            assert!(!raw.contains(tag), "{tag} in {path:?}");
        }
        assert!(
            raw.chars().all(|c| c == '\n' || !c.is_control()),
            "a control character in {path:?}"
        );
    }
    // And it is there, as text.
    let joined = view(&viewer, &session).joined();
    for text in hostile {
        assert!(joined.contains(text), "{text:?} is not shown as it is");
    }
    assert!(
        joined.contains(hidden_shown),
        "hidden characters are not shown"
    );
    says(&view(&viewer, ""), hostile[0]);
    says(&view(&viewer, &format!("view/commit/{commit}")), hostile[3]);
    // The field of the search holds what was searched, and the marks do not break the text apart.
    for text in hostile {
        let page = view(&viewer, &find(text));
        let form = page.forms().remove(0);
        let field = form.fields.iter().find(|field| field.name == "find");
        assert_eq!(field.unwrap().value, text);
        assert!(
            page.inside("mark").iter().any(|mark| mark == text),
            "{text:?} was not found"
        );
    }
}

// REQ-REDACT-001, REQ-NFR-006: the viewer would show a secret that the register does not even hold.
#[test]
fn a_secret_of_a_transcript_is_on_no_page() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let secrets = fake::secrets(63);
    let mut transcript = Transcript::new("my-agent", "run_1");
    for secret in &secrets {
        transcript = transcript.prompt(&secret.shown).shell("env", &secret.shown);
    }
    import(&sandbox, &repo, &transcript);
    repo.store()
        .add_records(&[agent_link(&repo.head(), SESSION)]);
    let viewer = Viewer::start(&repo);
    let pages = ["".to_string(), session_path(SESSION)].map(|path| viewer.page(&path));
    let document = viewer.api(&format!("/agent_sessions/{SESSION}"));
    for answer in pages.iter().chain([&document]) {
        answer.is(200).says("[REDACTED:");
        for secret in &secrets {
            assert!(
                !answer.text().contains(&secret.secret),
                "a secret of the kind {} is shown",
                secret.kind
            );
        }
    }
}

// ------------------------------------------------------------------------------------------------------ 4. refusals

/// A repository with one session on `HEAD`, for the tests about requests.
fn small(sandbox: &Sandbox, name: &str) -> Repo {
    let repo = sandbox.registered(name);
    import(sandbox, &repo, &sample(&repo, "run_1"));
    repo.store()
        .add_records(&[agent_link(&repo.head(), SESSION)]);
    repo
}

/// One request of each kind that the server answers with 200: a page, an endpoint, the lookup, a probe.
fn good_requests(viewer: &Viewer, commit: &str) -> Vec<(&'static str, Request)> {
    let body = format!(r#"{{"shas":["{commit}"]}}"#);
    vec![
        ("the page of commits", viewer.get_page("")),
        (
            "a page of a commit",
            viewer.get_page(&format!("view/commit/{commit}")),
        ),
        (
            "a page of a session",
            viewer.get_page(&session_path(SESSION)),
        ),
        ("the style sheet", viewer.get_page("-/assets/viewer.css")),
        (
            "the sessions of a commit",
            viewer.get_api(&format!("/commits/{commit}")),
        ),
        (
            "a session",
            viewer.get_api(&format!("/agent_sessions/{SESSION}")),
        ),
        ("the lookup", viewer.post_lookup(body.as_bytes())),
        ("liveness", viewer.get("/-/liveness")),
        ("readiness", viewer.get("/-/readiness")),
    ]
}

// REQ-SERVE-003: a page of another site that points a name at 127.0.0.1, or that posts to it, would read a transcript.
#[test]
fn a_foreign_host_or_origin_is_refused_whatever_else_is_right() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    let port = viewer.port;
    let near = if port == 65535 { port - 1 } else { port + 1 };
    let hosts = [
        "evil.example".to_string(),
        format!("evil.example:{port}"),
        format!("127.0.0.1:{near}"),
        format!("localhost:{near}"),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
        "127.0.0.1:80".to_string(),
        format!("LOCALHOST:{port}"),
        format!("localhost.:{port}"),
        format!("127.0.0.1.evil.example:{port}"),
        format!("127.1:{port}"),
        format!("0.0.0.0:{port}"),
        format!("[::1]:{port}"),
        format!("127.0.0.1:0{port}"),
        format!("127.0.0.1:{port}@evil.example"),
        String::new(),
    ];
    let origins = [
        "http://evil.example".to_string(),
        format!("http://evil.example:{port}"),
        format!("https://127.0.0.1:{port}"),
        format!("http://127.0.0.1:{near}"),
        "http://127.0.0.1".to_string(),
        "http://localhost".to_string(),
        format!("http://127.0.0.1:{port}/"),
        format!("http://127.0.0.1:{port}.evil.example"),
        "null".to_string(),
        String::new(),
    ];
    for (what, good) in good_requests(&viewer, &repo.head()) {
        viewer.send(&good).is(200);
        for host in [format!("127.0.0.1:{port}"), format!("localhost:{port}")] {
            viewer.send(&good.clone().with("Host", &host)).is(200);
            let origin = format!("http://{host}");
            viewer.send(&good.clone().header("Origin", &origin)).is(200);
        }
        viewer.send(&good.clone().without("Host")).refused(403);
        for host in &hosts {
            let answer = viewer.send(&good.clone().with("Host", host));
            assert_eq!(answer.status, 403, "{what} for the host {host:?}");
            answer.refused(403);
        }
        for origin in &origins {
            let request = good.clone().header("Origin", origin);
            let answer = viewer.send(&request);
            assert_eq!(answer.status, 403, "{what} for the origin {origin:?}");
            answer.refused(403);
            // A form of another site posts, to whatever path.
            let mut request = request.method("POST");
            if request.body.is_empty() {
                request.body = b"shas=1".to_vec();
            }
            viewer.send(&request).refused(403);
        }
    }
    // These two are judged before the key, the path and the method.
    for target in ["/", "/nowhere", "/commits/sessions/lookup"] {
        let request = viewer.get(target).method("PUT");
        viewer.send(&request).refused(401);
        viewer
            .send(&request.clone().with("Host", "evil.example"))
            .refused(403);
        viewer
            .send(&request.header("Origin", "http://evil.example"))
            .refused(403);
    }
}

// REQ-SERVE-003: a page of another site that embeds an address of the viewer would make it read the ledger; or a person
// could not open the printed address from another program.
#[test]
fn a_request_of_another_site_is_refused_at_the_root_and_answered_under_the_key() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    for (what, good) in good_requests(&viewer, &repo.head()) {
        let is_page = good.target.contains(viewer.key());
        for site in [
            "same-origin",
            "none",
            "cross-site",
            "same-site",
            "SAME-ORIGIN",
        ] {
            let answer = viewer.send(&good.clone().header("Sec-Fetch-Site", site));
            let expected = match site {
                "same-origin" | "none" => 200,
                _ if is_page => 200,
                _ => 403,
            };
            assert_eq!(answer.status, expected, "{what} from {site}");
            if expected == 403 {
                answer.refused(403);
            }
        }
    }
    // After the key: a request without it learns that it has none.
    let request = viewer.get(&format!("/commits/{}", repo.head()));
    viewer
        .send(&request.header("Sec-Fetch-Site", "cross-site"))
        .refused(401);
}

// REQ-SERVE-003: the site is judged "after the key and after the path is found […], before the method, and only for the
// paths at the root" (ARCHITECTURE §5.12). Another order would tell another site what exists, or a program the wrong fault.
#[test]
fn the_site_of_a_request_is_judged_between_its_path_and_its_method() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    let mut wrong = Vec::new();
    let mut check = |what: &str, request: Request, expected: u16| {
        let answer = viewer.send(&request);
        if answer.status != expected {
            wrong.push(format!("{what}: {expected} and not {}", answer.shown()));
            return;
        }
        answer.refused(expected);
        // `Allow` is on a 405, and on no other answer (`send` checks that).
        assert_eq!(answer.header("Allow").is_some(), expected == 405, "{what}");
    };
    let cross = |request: Request| request.header("Sec-Fetch-Site", "cross-site");
    let same = |request: Request| request.header("Sec-Fetch-Site", "same-origin");
    for (what, good) in good_requests(&viewer, &repo.head()) {
        let is_page = good.target.contains(viewer.key());
        let other = good.method("PUT");
        // A path of the table with a method that it does not take. Under the key the site does not count.
        let expected = if is_page { 405 } else { 403 };
        check(
            &format!("PUT of {what}, cross-site"),
            cross(other.clone()),
            expected,
        );
        check(
            &format!("PUT of {what}, same-origin"),
            same(other.clone()),
            405,
        );
        check(&format!("PUT of {what}, no site"), other, 405);
    }
    for target in ["/nowhere", "/-/nowhere", "/commits", "/metrics"] {
        for method in ["GET", "PUT"] {
            // A path that is not in the table: the key comes first, then the path.
            let what = format!("{method} {target}, cross-site");
            let with_key = viewer.get_api(target).method(method);
            check(&format!("{what}, with the key"), cross(with_key), 404);
            let without = viewer.get(target).method(method);
            check(&format!("{what}, without"), cross(without), 401);
        }
    }
    check(
        "an unknown page, cross-site",
        cross(viewer.get_page("nowhere")),
        404,
    );
    // An endpoint without the key says nothing about the site or the method.
    let endpoint = viewer.get(&format!("/commits/{}", repo.head()));
    check(
        "an endpoint, cross-site, without",
        cross(endpoint.clone()),
        401,
    );
    check(
        "PUT of an endpoint, without",
        cross(endpoint.method("PUT")),
        401,
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ------------------------------------------------------------------------------------------------ 5. the endpoints

// REQ-SERVE-002: a client of GitRegister would not find the sessions of the commits that it asks for.
#[test]
fn the_lookup_answers_for_up_to_500_commits_in_their_order() {
    let sandbox = Sandbox::new();
    let (repo, ids) = history(&sandbox, "code", 30);
    let mut records = vec![
        agent_link(&ids[0], "my-agent:b"),
        agent_link(&ids[0], "my-agent:a"),
        link_record(
            &ids[0],
            "my-agent:a",
            AT,
            r#""kind":"manual","evidence":[]"#,
        ),
        agent_link(&ids[1], "my-agent:withdrawn"),
        void_record(&ids[1], "my-agent:withdrawn", AT + 5),
    ];
    records.extend(ids[3..].iter().map(|id| agent_link(id, SESSION)));
    repo.store().add_records(&records);
    let viewer = Viewer::start(&repo);
    let element = |id: &str, sessions: &[&str]| {
        let sessions: Vec<String> = sessions
            .iter()
            .map(|session| format!(r#"{{"client_ref":"{session}"}}"#))
            .collect();
        format!(r#"{{"sha":"{id}","sessions":[{}]}}"#, sessions.join(","))
    };
    let expect = |asked: &[&str], elements: &[String]| {
        let answer = viewer.lookup(asked);
        let expected = format!(r#"{{"commits":[{}]}}"#, elements.join(","));
        assert_eq!(answer.is(200).json(), Json::parse(&expected).unwrap());
    };
    // One; one with two sessions, of which one has two links; one without a link; one whose link is withdrawn; one that
    // is no commit here.
    expect(&[&ids[3]], &[element(&ids[3], &[SESSION])]);
    expect(
        &[&ids[0]],
        &[element(&ids[0], &["my-agent:a", "my-agent:b"])],
    );
    let unknown = "f".repeat(40);
    expect(&[&ids[2]], &[]);
    expect(&[&ids[1]], &[]);
    expect(&[&unknown], &[]);
    expect(&[], &[]);
    // 500, those with a session among many without, in an order that is not that of the history.
    let mut asked: Vec<String> = (0..500).map(|n| format!("{n:040x}")).collect();
    let mut elements = Vec::new();
    for (n, id) in ids[3..].iter().rev().enumerate() {
        asked[n * 17 + 3] = id.clone();
        elements.push(element(id, &[SESSION]));
    }
    let mut asked: Vec<&str> = asked.iter().map(String::as_str).collect();
    expect(&asked, &elements);
    asked.push(&ids[0]);
    assert_eq!(asked.len(), 501);
    viewer.lookup(&asked).refused_in_json(400);
    // More members, and any spaces, are no fault.
    let body = format!(
        "\n{{ \"more\": {{\"a\": [1, null]}},\t\"shas\" : [ \"{}\" ] }}\n",
        ids[3]
    );
    viewer
        .send(&viewer.post_lookup(body.as_bytes()))
        .is(200)
        .says(&ids[3]);
}

// REQ-SERVE-002, REQ-NFR-008: a body that is no list of commits would be answered with "no sessions".
#[test]
fn a_lookup_that_cannot_be_read_is_refused() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    let head = repo.head();
    let deep = format!("{}{}", "[".repeat(30_000), "]".repeat(30_000));
    for body in [
        "",
        "shas",
        "shas=1",
        "[]",
        "null",
        "{}",
        r#"{"shas":null}"#,
        r#"{"shas":"x"}"#,
        r#"{"shas":{}}"#,
        r#"{"shas":[1]}"#,
        r#"{"shas":["HEAD"]}"#,
        r#"{"shas":["--all"]}"#,
        &format!(r#"{{"shas":["{}"]}}"#, &head[..12]),
        &format!(r#"{{"shas":["{head}""#),
        &format!(r#"{{"shas":["{head}"]}} x"#),
        &format!(r#"{{"shas":["{head}",null]}}"#),
        &format!(r#"{{"shas":{deep}}}"#),
    ] {
        let start: String = body.chars().take(60).collect();
        let answer = viewer.send(&viewer.post_lookup(body.as_bytes()));
        assert_eq!(answer.status, 400, "for the body {start:?}");
        answer.refused_in_json(400);
    }
    viewer
        .send(&viewer.post_lookup(b"{\"shas\":[\"\xff\xfe\"]}"))
        .refused_in_json(400);
}

// REQ-SERVE-002: a client would get the sessions of a commit, or a session, in another form than it reads.
#[test]
fn a_commit_and_a_session_have_the_documents_of_gitregister() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let first = repo.git(&["rev-parse", "HEAD~1"]);
    let head = repo.head();
    repo.store().add_records(&[
        agent_link(&head, "my-agent:other"),
        agent_link(&head, "my-agent:withdrawn"),
        void_record(&head, "my-agent:withdrawn", AT + 5),
    ]);
    let viewer = Viewer::start(&repo);
    let sessions = |commit: &str| -> BTreeSet<String> {
        let document = viewer.api(&format!("/commits/{commit}")).is(200).json();
        assert_eq!(document.keys(), ["sessionIds"]);
        let ids = document.at("sessionIds").items();
        ids.iter().map(|id| id.text().to_string()).collect()
    };
    assert_eq!(
        sessions(&head),
        [SESSION, "my-agent:other"].map(session_id).into()
    );
    assert_eq!(sessions(&first), BTreeSet::new());
    for name in ["HEAD", &head[..12], &format!("{head}/sessions"), ""] {
        viewer.api(&format!("/commits/{name}")).refused(404);
    }

    let id = session_id(SESSION);
    let printed = repo.register(&["transcript", SESSION, "--json"]);
    let printed = printed.ok().json();
    for name in [SESSION, &id, &encoded(SESSION)] {
        let document = viewer
            .api(&format!("/agent_sessions/{name}"))
            .is(200)
            .json();
        assert_eq!(
            document, printed,
            "another document than the command prints"
        );
        // The members of contract v1, from the sample in docs/research/gitlab-gitregister.md §7.
        let keys = |path: &str| -> BTreeSet<&str> {
            let value = if path.is_empty() {
                &document
            } else {
                document.at(path)
            };
            value.keys().into_iter().collect()
        };
        for (path, members) in [
            (
                "",
                "contractVersion id title status statusLabel provider actor startedAt endedAt summary links metrics transcript access origin",
            ),
            ("provider", "kind label agent model client version"),
            ("links.0", "type ref title url"),
            ("metrics", "steps tokens costUsd activeDurationMs"),
            ("transcript.1", "id kind at actor text tool subType"),
            ("transcript.1.tool", "name args summary result status"),
            ("access", "level reason transcriptAvailable redacted"),
            ("origin", "adapter nativeId url"),
        ] {
            assert_eq!(
                keys(path),
                members.split(' ').collect(),
                "the members of {path:?}"
            );
        }
        assert_eq!(document.at("contractVersion").number(), 1);
        assert_eq!(document.at("id").text(), id);
        assert_eq!(document.at("links.0.ref").text(), head);
        assert_eq!(document.at("metrics.tokens").number(), 1234);
    }
    for name in ["my-agent:none", &"0".repeat(64)] {
        viewer
            .api(&format!("/agent_sessions/{name}"))
            .refused_in_json(404);
    }
}

// REQ-SERVE-002, REQ-NFR-009: a client of the contract would get a document that it cannot read for a session that the
// register knows, or take a session whose content is not here for one without entries.
#[test]
fn a_session_without_its_transcript_is_a_summary_document() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let head = repo.head();
    // One that is known from a link alone, and one whose entry is here and whose content is not.
    import(&sandbox, &repo, &sample(&repo, "gone"));
    let gone = session_id("my-agent:gone");
    repo.store().git(&[
        "update-ref",
        "-d",
        &format!("refs/register/sessions/{}/{gone}", &gone[..2]),
    ]);
    repo.store().add_records(&[
        agent_link(&head, "my-agent:gone"),
        agent_link(&head, "my-agent:other"),
    ]);
    let viewer = Viewer::start(&repo);
    let whole = viewer
        .api(&format!("/agent_sessions/{SESSION}"))
        .is(200)
        .json();
    let members = |document: &Json| -> BTreeSet<String> {
        document.keys().into_iter().map(str::to_string).collect()
    };
    for session in ["my-agent:gone", "my-agent:other"] {
        let id = session_id(session);
        for name in [session, &id] {
            let answer = viewer.api(&format!("/agent_sessions/{name}"));
            let document = answer.is(200).json();
            // The same members as a whole document has, so none that says `error`.
            assert_eq!(members(&document), members(&whole), "{}", answer.shown());
            for part in ["provider", "metrics", "access", "origin"] {
                let (this, that) = (document.at(part), whole.at(part));
                assert_eq!(members(this), members(that), "{part} of {session}");
            }
            let native = session.trim_start_matches("my-agent:");
            for (path, value) in [
                ("contractVersion", "1".to_string()),
                ("id", format!("\"{id}\"")),
                ("status", "\"finished\"".to_string()),
                ("statusLabel", "\"Finished\"".to_string()),
                ("provider.kind", "\"my-agent\"".to_string()),
                ("actor", "null".to_string()),
                ("summary", "null".to_string()),
                (
                    "links",
                    format!(r#"[{{"type":"commit","ref":"{head}","title":null,"url":null}}]"#),
                ),
                ("transcript", "[]".to_string()),
                ("access.level", "\"summary\"".to_string()),
                ("access.reason", "\"not-local\"".to_string()),
                ("access.transcriptAvailable", "false".to_string()),
                ("access.redacted", r#"["transcript"]"#.to_string()),
                ("origin.adapter", "\"gitregister\"".to_string()),
                ("origin.nativeId", format!("\"{native}\"")),
                ("origin.url", "null".to_string()),
            ] {
                let expected = Json::parse(&value).unwrap();
                assert_eq!(*document.at(path), expected, "{path} of {session}");
            }
        }
    }
    // What the ledger knows of a session that was captured is there without its content.
    let document = viewer.api("/agent_sessions/my-agent:gone").json();
    assert_eq!(document.at("startedAt").text(), "2026-01-05T00:00:00Z");
    assert_eq!(document.at("endedAt").text(), "2026-01-05T00:00:30Z");
}

// REQ-SERVE-002: a monitor would take a register that cannot be read for a good one, or the viewer for dead.
#[test]
fn the_probes_tell_a_store_that_cannot_be_read() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut viewer = Viewer::start(&repo);
    let probe = |viewer: &Viewer, name: &str| {
        let answer = viewer.send(&viewer.get(&format!("/-/{name}")));
        (answer.status, answer.text().trim_end().to_string())
    };
    let ok = (200, "ok".to_string());
    assert_eq!(probe(&viewer, "liveness"), ok);
    assert_eq!(probe(&viewer, "readiness"), ok);
    let store = repo.store().path;
    let aside = store.with_extension("aside");
    let head = std::fs::read(store.join("HEAD")).unwrap();
    let ledger = store.join(e2e::LEDGER);
    let packed = store.join("packed-refs");
    let value = repo.store().ledger_head().unwrap();
    for what in [
        "the store is gone",
        "it is no repository",
        "the ledger is damaged",
    ] {
        match what {
            "the store is gone" => std::fs::rename(&store, &aside).unwrap(),
            "it is no repository" => std::fs::write(store.join("HEAD"), "x").unwrap(),
            _ => {
                assert!(ledger.is_file() || packed.is_file());
                std::fs::create_dir_all(ledger.parent().unwrap()).unwrap();
                std::fs::write(&ledger, format!("{}\n", "1".repeat(40))).unwrap();
            }
        }
        let (status, text) = probe(&viewer, "readiness");
        assert_eq!(status, 503, "readiness when {what}: {text}");
        // The probe takes no key, so it says nothing of the content or of the place.
        assert!(!text.contains(e2e::text(&repo.dir)), "it names a path");
        assert_eq!(probe(&viewer, "liveness"), ok, "liveness when {what}");
        // No answer says that there are no sessions.
        let commit = repo.head();
        for (name, request) in good_requests(&viewer, &commit) {
            if name.ends_with("ness") || name == "the style sheet" {
                continue;
            }
            let answer = viewer.send(&request);
            assert!(
                answer.status >= 500,
                "{name} when {what}: {}",
                answer.shown()
            );
            if request.target.contains(viewer.key()) {
                answer.refused(answer.status);
            } else {
                answer.refused_in_json(answer.status);
            }
        }
        assert!(viewer.runs());
        match what {
            "the store is gone" => std::fs::rename(&aside, &store).unwrap(),
            "it is no repository" => std::fs::write(store.join("HEAD"), &head).unwrap(),
            _ => std::fs::write(&ledger, format!("{value}\n")).unwrap(),
        }
        assert_eq!(probe(&viewer, "readiness"), ok, "after {what}");
        viewer.page("").is(200);
    }
}

// --------------------------------------------------------------------------------------------- 6. methods and paths

const METHODS: [&str; 8] = [
    "GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE",
];

// REQ-SERVE-002, REQ-SERVE-003: a request could write, or ask a server that only reads for what it does not do.
#[test]
fn every_path_has_its_methods_and_no_other() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    for (what, good) in good_requests(&viewer, &repo.head()) {
        let allowed: BTreeSet<&str> = match good.method.as_str() {
            "POST" => ["POST"].into(),
            _ => ["GET", "HEAD"].into(),
        };
        let whole = viewer.send(&good);
        for method in METHODS {
            let answer = viewer.send(&good.clone().method(method));
            if !allowed.contains(method) {
                assert_eq!(answer.status, 405, "{method} of {what}");
                let allow: BTreeSet<&str> = answer
                    .header("Allow")
                    .unwrap_or_else(|| panic!("no Allow for {method} of {what}"))
                    .split(',')
                    .map(str::trim)
                    .collect();
                assert_eq!(allow, allowed, "Allow of {what}");
                if method != "HEAD" {
                    answer.refused(405);
                }
                continue;
            }
            // `HEAD` has the status and the headers of `GET` (that it has no body is checked for every answer).
            assert_eq!(answer.status, 200, "{method} of {what}");
            assert_eq!(answer.headers, whole.headers, "{method} of {what}");
        }
    }
}

// REQ-SERVE-003: a path that is not in the table would show something, or a file of the machine.
#[test]
fn a_path_that_is_not_in_the_table_is_404_whatever_the_method() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let canary = "a canary in a file";
    repo.write("canary.txt", canary);
    std::fs::write(repo.register_dir().join("canary.txt"), canary).unwrap();
    sandbox.file("canary.txt", canary);
    let viewer = Viewer::start(&repo);
    let (key, head) = (viewer.key().to_string(), repo.head());
    let absolute = format!("{}/canary.txt", e2e::text(&repo.dir));
    // Under the key.
    for path in [
        "nowhere",
        "view",
        "view/",
        "view/commit",
        "view/commit/",
        "view/session/",
        "-/assets",
        "-/assets/",
        "-/assets/other.css",
        "-/liveness",
        "-/readiness",
        "metrics",
        &format!("commits/{head}"),
        &format!("agent_sessions/{SESSION}"),
        "commits/sessions/lookup",
        &format!("view/commit/{head}/"),
        &format!("view/commit/{head}/x"),
        "canary.txt",
        "../canary.txt",
        &format!("../{key}/"),
        "-/assets/../../../canary.txt",
        "-/assets/..%2f..%2f..%2fcanary.txt",
        "-/assets/%2e%2e/%2e%2e/canary.txt",
        "-/assets/..%5c..%5ccanary.txt",
        "-/assets/viewer.css%00",
        "-/assets/viewer.css%2f..%2f..%2fcanary.txt",
        "-%2fassets%2fviewer.css",
        "view/session/..%2f..%2f..%2f..%2f..%2fcanary.txt",
        "view/session/../../canary.txt",
        &format!("view/commit/..%2f{head}"),
        &absolute,
        &encoded(&absolute),
        "/",
        "//evil.example/",
    ] {
        for method in ["GET", "PUT"] {
            let answer = viewer.send(&viewer.get_page(path).method(method));
            assert_eq!(
                answer.status,
                404,
                "{method} of {path:?}: {}",
                answer.shown()
            );
            answer.refused(404).hides(canary);
        }
    }
    // The key without the slash after it: no redirect, which would name the key.
    viewer.send(&viewer.get(&format!("/{key}"))).refused(404);
    viewer
        .send(&viewer.get(&format!("/{key}?all=1")))
        .refused(404);
    // Beside the endpoints, with the key in its header: the write endpoints of GitRegister and the paths that it is
    // known to have more of are not there.
    for (method, target) in [
        ("POST", format!("/commits/{head}/sessions")),
        ("GET", format!("/commits/{head}/")),
        ("GET", "/commits/..%2f..%2fcanary.txt".to_string()),
        ("GET", "/agent_sessions/".to_string()),
        ("GET", "/agent_sessions/..%2f..%2fcanary.txt".to_string()),
    ] {
        let answer = viewer.send(&viewer.get_api(&target).method(method));
        answer.refused(404).hides(canary);
    }
}

// REQ-SERVE-002, REQ-SERVE-003: "a path that is not in the table below is 404 whatever the method", after the key, and a
// program that sends the right key in the header has it. With 401 it would look for a fault in its key.
#[test]
fn a_program_with_the_key_learns_that_a_path_is_not_there() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    let address = format!("http://127.0.0.1:{}", viewer.port);
    let mut wrong = Vec::new();
    for target in [
        "/metrics".to_string(),
        format!("/commits/{}/sessions", repo.head()),
        "/blobs/1".to_string(),
        "/commits".to_string(),
        "/repository".to_string(),
        "/".to_string(),
        "*".to_string(),
        format!("{address}/commits/{}", repo.head()),
        format!("{address}/-/liveness"),
    ] {
        let answer = viewer.send(&viewer.get_api(&target));
        let kind = answer.header("Content-Type").unwrap_or_default();
        if answer.status != 404 || !kind.starts_with("text/plain") {
            wrong.push(format!("{target}: {}", answer.shown()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// -------------------------------------------------------------------------------------------------------- 7. limits

/// Sends bytes that are more than a request, or less, and returns the answer when there is one.
fn send_raw(viewer: &Viewer, bytes: &[u8]) -> Option<Answer> {
    let back = viewer.exchange(bytes);
    if back.is_empty() {
        return None;
    }
    let answer = Answer::parse(&back, false);
    viewer.check(&answer);
    Some(answer)
}

/// Long enough for any next answer, and far below the 30 s and 5 s that a stuck client may take. A machine under load
/// needs some of it.
const NEXT: Duration = Duration::from_secs(4);

// REQ-SERVE-003, REQ-NFR-008: a request without a bound would take the memory of the machine, or the server would end.
#[test]
fn a_request_over_a_size_is_refused_and_the_next_is_answered() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut viewer = Viewer::start(&repo);
    let commit = repo.head();
    // Header lines: 100 with `Host` are taken, 101 are not.
    let with_lines = |viewer: &Viewer, count: usize| {
        let mut request = viewer.get_page("");
        for n in request.headers.len()..count {
            request = request.header(&format!("X-Line-{n}"), "x");
        }
        request
    };
    viewer.send(&with_lines(&viewer, 100)).is(200);
    // The whole of the request line and the headers: 16 KiB.
    let with_bytes = |viewer: &Viewer, bytes: usize| {
        let request = viewer.get_page("").header("X-Long", "");
        let more = bytes - request.bytes().len();
        request.with("X-Long", &"x".repeat(more))
    };
    assert_eq!(with_bytes(&viewer, 16_000).bytes().len(), 16_000);
    viewer.send(&with_bytes(&viewer, 16_000)).is(200);
    let long_line = viewer.get_page(&format!("?colour={}", "x".repeat(17_000)));
    for (what, request) in [
        ("101 header lines", with_lines(&viewer, 101)),
        ("headers over 16 KiB", with_bytes(&viewer, 16 * 1024 + 200)),
        ("headers of 1 MiB", with_bytes(&viewer, MIB)),
        ("a request line over 16 KiB", long_line),
    ] {
        let answer = viewer.send(&request);
        assert!(
            matches!(answer.status, 400 | 431),
            "{what}: {}",
            answer.shown()
        );
        answer.refused(answer.status);
        viewer.answers_within(NEXT);
    }
    // A body of 64 KiB is taken, and one byte more is not, whether it arrives or is only announced.
    let mut body = format!(r#"{{"shas":["{commit}"]}}"#).into_bytes();
    body.resize(64 * 1024, b' ');
    viewer
        .send(&viewer.post_lookup(&body))
        .is(200)
        .says(&commit);
    body.push(b' ');
    viewer.send(&viewer.post_lookup(&body)).refused(413);
    viewer.answers_within(NEXT);
    body.resize(4 * MIB, b' ');
    viewer.send(&viewer.post_lookup(&body)).refused(413);
    viewer.answers_within(NEXT);
    for length in [
        "65537",
        "99999999999",
        "18446744073709551616",
        "999999999999999999999999",
    ] {
        let request = viewer
            .get_api("/commits/sessions/lookup")
            .header("Content-Length", length);
        let head = String::from_utf8(request.bytes()).unwrap();
        let answer = send_raw(&viewer, head.replacen("GET", "POST", 1).as_bytes());
        let answer = answer.expect("an answer");
        let status = answer.status;
        assert!(matches!(status, 400 | 413), "{status} for {length}");
        answer.refused(status);
        viewer.answers_within(NEXT);
    }
}

// REQ-SERVE-003, REQ-NFR-008: bytes that are no request would end the server, or be taken for a request of the owner.
#[test]
fn what_is_no_request_is_refused_and_the_next_is_answered() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut viewer = Viewer::start(&repo);
    let host = format!("Host: 127.0.0.1:{}\r\n", viewer.port);
    let key = viewer.key().to_string();
    let get = |rest: &str| format!("GET /{key}/ HTTP/1.1\r\n{host}{rest}\r\n").into_bytes();
    let requests: Vec<(&str, Vec<u8>)> = vec![
        ("only line ends", b"\r\n\r\n\r\n".to_vec()),
        ("one word", b"HELLO\r\n\r\n".to_vec()),
        (
            "no version",
            format!("GET /{key}/\r\n{host}\r\n").into_bytes(),
        ),
        (
            "four words",
            format!("GET /{key}/ x HTTP/1.1\r\n{host}\r\n").into_bytes(),
        ),
        (
            "another protocol",
            format!("GET /{key}/ SMTP/1.1\r\n{host}\r\n").into_bytes(),
        ),
        (
            "no slash",
            format!("GET {key}/ HTTP/1.1\r\n{host}\r\n").into_bytes(),
        ),
        (
            "bytes that are no text",
            [b"\xff\xfe\x00\x80".repeat(20), b"\r\n\r\n".to_vec()].concat(),
        ),
        (
            "the start of TLS",
            b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n\r\n".to_vec(),
        ),
        ("a line without a colon", get("nothing\r\n")),
        ("a space before the colon", get("X-A : b\r\n")),
        ("a header without a name", get(": b\r\n")),
        ("a folded header", get("X-A: b\r\n c\r\n")),
        ("two hosts", get("Host: evil.example\r\n")),
        ("two hosts, the same", get(&host)),
    ];
    for (what, bytes) in requests {
        // Closing without an answer would be allowed for none of them, but a person sees either.
        let answer = send_raw(&viewer, &bytes).unwrap_or_else(|| panic!("no answer: {what}"));
        assert!(
            (400..500).contains(&answer.status),
            "{what}: {}",
            answer.shown()
        );
        viewer.answers_within(NEXT);
    }
    // Of two requests on one connection the first is answered, and the connection is closed.
    let two = [get(""), get("")].concat();
    let back = viewer.exchange(&two);
    let text = String::from_utf8_lossy(&back);
    assert_eq!(text.matches("HTTP/1.1 ").count(), 1, "more than one answer");
    // An answer to a body whose length is said twice, and to one that comes in chunks, is never a 200 for a part.
    for lines in [
        "Content-Length: 11\r\nContent-Length: 2\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Content-Length: 11\r\nTransfer-Encoding: chunked\r\n",
        "Content-Length: x\r\n",
        "Content-Length: -1\r\n",
        "Content-Length: +11\r\n",
    ] {
        let head = format!(
            "POST /commits/sessions/lookup HTTP/1.1\r\n{host}Authorization: Bearer {key}\r\n{lines}\r\n"
        );
        let bytes = format!("{head}{{\"shas\":[]}}");
        if let Some(answer) = send_raw(&viewer, bytes.as_bytes()) {
            assert!(
                (400..=501).contains(&answer.status),
                "{lines:?}: {}",
                answer.shown()
            );
        }
        viewer.answers_within(NEXT);
    }
}

// REQ-SERVE-003: a client that does not finish its request would keep everybody else out for as long as it likes.
#[test]
fn a_request_that_never_ends_is_given_up_after_five_seconds() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut viewer = Viewer::start(&repo);
    // A byte now and then, so that no single read waits long.
    let start = Instant::now();
    let mut slow = viewer.connect();
    let mut writer = slow.try_clone().unwrap();
    let head = format!(
        "GET /{}/ HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Slow: ",
        viewer.key(),
        viewer.port
    );
    writer.write_all(head.as_bytes()).unwrap();
    let drip = std::thread::spawn(move || {
        while writer.write_all(b"x").is_ok() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let back = read_to_end(&mut slow);
    let took = start.elapsed();
    drop(slow);
    let answer = Answer::parse(&back, false);
    viewer.check(&answer);
    answer.refused(408);
    assert!(
        (Duration::from_secs(4)..Duration::from_secs(12)).contains(&took),
        "given up after {took:?}"
    );
    viewer.answers_within(NEXT);
    drip.join().unwrap();
    // A body that does not come to its announced end.
    let mut request = viewer.post_lookup(b"{\"shas\":[]}").bytes();
    request.truncate(request.len() - 3);
    let start = Instant::now();
    let answer = send_raw(&viewer, &request).expect("an answer");
    answer.refused(408);
    assert!(start.elapsed() < Duration::from_secs(12));
    viewer.answers_within(NEXT);
}

/// Whether the work is done within the limit at least once. The limit is a time that the server waits when it does the
/// wrong thing, so the wrong thing is never done within it, and a busy machine has more than one chance.
fn is_once_within(limit: Duration, mut work: impl FnMut()) -> bool {
    (0..10).any(|_| {
        let start = Instant::now();
        work();
        start.elapsed() < limit
    })
}

// REQ-SERVE-003: a browser opens connections ahead, and each would hold the next page for five seconds.
#[test]
fn a_connection_that_says_nothing_is_closed_after_half_a_second() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    // How long a client is waited for that has begun to speak: five seconds.
    let start = Instant::now();
    let mut slow = viewer.connect();
    slow.write_all(b"G").unwrap();
    Answer::parse(&read_to_end(&mut slow), false).refused(408);
    let slow = start.elapsed();
    // One that says nothing has a tenth of that. It is waited for, and never as long.
    let is_soon_closed = is_once_within(slow / 2, || {
        let start = Instant::now();
        let back = read_to_end(&mut viewer.connect());
        let took = start.elapsed();
        assert!(back.is_empty(), "an answer to nothing");
        assert!(took > Duration::from_millis(400), "closed after {took:?}");
    });
    assert!(is_soon_closed, "a slow one is given up after {slow:?}");
    // Three of them, and the page after them.
    let is_soon_there = is_once_within(slow, || {
        let _silent = [viewer.connect(), viewer.connect(), viewer.connect()];
        viewer.page("").is(200);
    });
    assert!(is_soon_there, "the page waited for a silent client");
    // Clients that go away: before a word, in the middle of a request, and before the answer.
    let is_soon_there = is_once_within(slow, || {
        drop(viewer.connect());
        for part in [10, 60] {
            let mut stream = viewer.connect();
            stream
                .write_all(&viewer.get_page("").bytes()[..part])
                .unwrap();
        }
        let mut stream = viewer.connect();
        stream
            .write_all(&viewer.get_page(&session_path(SESSION)).bytes())
            .unwrap();
        drop(stream);
        viewer.send(&viewer.get("/-/liveness")).is(200);
    });
    assert!(
        is_soon_there,
        "the answer waited for a client that has gone"
    );
}

// REQ-SERVE-003, REQ-SERVE-001, REQ-STORE-007: a client that never reads its answer would stop the viewer for good; and
// the commands beside a viewer that is stuck would wait for it.
#[test]
fn a_client_that_never_reads_is_given_up_and_delays_no_command() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    // Each `&` of the text is five bytes of the page, which is then larger than what two sockets take.
    let transcript = Transcript::new("my-agent", "large")
        .response(&"&".repeat(MIB))
        .response(&"&".repeat(MIB - 100));
    import(&sandbox, &repo, &transcript);
    let viewer = Viewer::start(&repo);
    let path = session_path("my-agent:large");
    assert!(viewer.page(&path).body.len() > 8 * MIB);
    let start = Instant::now();
    let mut stuck = viewer.connect();
    stuck.write_all(&viewer.get_page(&path).bytes()).unwrap();
    // The start of the answer is here, so the server is at it.
    stuck.read_exact(&mut [0; 8]).unwrap();
    // The commands beside it. The server stands still meanwhile, so it cannot give the client up before they are done,
    // however long they take. A command that waits for something of the server fails.
    viewer.stand_still(true);
    let event = queue_event(&repo, &repo.head(), 1);
    e2e::eventually(
        "the drain consumed the event while the viewer stood still",
        || {
            repo.register(&["drain"]).ok();
            (!event.exists()).then_some(())
        },
        || repo.state_of_the_register(),
    );
    assert!(!event.exists(), "the drain did not handle the event");
    let more = Transcript::new("my-agent", "beside").prompt("Meanwhile.");
    import(&sandbox, &repo, &more);
    repo.register(&["link", "HEAD", "my-agent:beside"]).ok();
    viewer.stand_still(false);
    // The next request waits until the server gives the client up, 30 s after it began to answer. If it never does, there
    // is no answer.
    viewer.send(&viewer.get("/-/liveness")).is(200);
    let took = start.elapsed();
    assert!(
        took > Duration::from_secs(20),
        "the server was not stuck, so nothing was tested: {took:?}"
    );
    drop(stuck);
    says(&view(&viewer, ""), "my-agent:beside");
}

// ----------------------------------------------------------------------------------------------------- 8. read-only

// REQ-SERVE-001, REQ-SERVE-002, REQ-LEDGER-001, REQ-STORE-004: a look at a page would change the register or the
// repository, or a page would show what was there when the server started.
#[test]
fn the_server_writes_nothing_and_reads_again_for_each_request() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    repo.make_messy();
    queue_event(&repo, &repo.head(), 1);
    let head = repo.head();
    let id = session_id(SESSION);
    let (code, register) = (repo.picture(), repo.store().whole_picture());
    let rest =
        |sandbox: &Sandbox| ["home", "tmp"].map(|dir| files_with(&sandbox.path(dir), "").len());
    let around = rest(&sandbox);
    let viewer = Viewer::start(&repo);
    for (_, good) in good_requests(&viewer, &head) {
        for method in METHODS {
            viewer.send(&good.clone().method(method));
        }
        viewer.send(&good.clone().with("Host", "evil.example"));
        viewer.send(&good.clone().header("Origin", "null"));
    }
    for path in [
        "?all=1",
        "?rev=HEAD~1&all=1",
        "?rev=nope",
        "nowhere",
        &format!("view/session/{id}?find=issue&kind=prompt&at=1"),
        "view/session/my-agent:none",
        &format!("view/commit/{}", "f".repeat(40)),
    ] {
        viewer.page(path);
    }
    viewer.send(&viewer.get("/"));
    viewer.send(&viewer.post_lookup(b"x"));
    viewer.exchange(b"x\r\n\r\n");
    let same = |when: &str| {
        code.assert_same(&repo.picture());
        let lines = register.differences(&repo.store().whole_picture());
        assert!(
            lines.is_empty(),
            "the register changed {when}:\n{}",
            lines.join("\n")
        );
    };
    same("while the server ran");
    assert_eq!(rest(&sandbox), around, "files beside the repository");
    // What happens meanwhile is there at the next request.
    repo.git(&["stash", "drop", "-q"]);
    repo.git(&["reset", "-q", "--hard"]);
    assert!(!view(&viewer, "?all=1").text().contains("Made meanwhile"));
    let commit = repo.commit("Made meanwhile");
    says(&view(&viewer, "?all=1"), "Made meanwhile");
    assert!(!view(&viewer, "").commits().contains(&commit));
    import(&sandbox, &repo, &sample(&repo, "meanwhile"));
    repo.register(&["link", "HEAD", "my-agent:meanwhile"]).ok();
    let page = view(&viewer, "");
    assert_eq!(page.commits()[0], commit);
    says(&page, "my-agent:meanwhile");
    viewer
        .api(&format!("/commits/{commit}"))
        .is(200)
        .says(&session_id("my-agent:meanwhile"));
    // And what is withdrawn is gone.
    repo.register(&["unlink", "HEAD", "my-agent:meanwhile"])
        .ok();
    assert!(!view(&viewer, "").commits().contains(&commit));
}

// REQ-SERVE-001, REQ-LINEAGE-001: after an amend, a cherry-pick and a rebase the viewer would show the commits of before.
#[test]
fn rewritten_commits_are_shown_as_they_are_now() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let old = repo.head();
    let viewer = Viewer::start(&repo);
    let amend = ["commit", "-q", "--amend", "-m", "Second commit, amended"];
    repo.git(&amend);
    let amended = repo.head();
    assert_ne!(old, amended);
    repo.settle();
    let page = view(&viewer, "");
    assert_eq!(page.commits(), [amended.as_str()], "after the amend");
    let page = view(&viewer, &format!("view/commit/{amended}"));
    for phrase in phrases_of_show(&repo, &amended) {
        says(&page, &phrase);
    }
    says(&page, "rewrite:amend");
    // The old commit is still an object, and still has its page.
    says(&view(&viewer, &format!("view/commit/{old}")), SESSION);
    // A cherry-pick and a squash merge have no link of their own: the viewer does not make one up.
    repo.git(&["branch", "work"]);
    repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
    repo.commit("Other work");
    repo.git(&["cherry-pick", "work"]);
    let picked = repo.head();
    repo.settle();
    let linked = repo.register(&["show", &picked, "--json"]).ok().json();
    let has_link = !linked.at("commits.0.sessions").items().is_empty();
    assert_eq!(view(&viewer, "").commits().contains(&picked), has_link);
    assert_eq!(view(&viewer, "?rev=work").commits(), [amended.as_str()]);
}

// ----------------------------------------------------------------------------------------------------- 9. the port

// REQ-SERVE-001, REQ-INST-005: a person would not learn why nothing starts, or what to do.
#[test]
fn a_port_that_is_taken_is_named_with_its_option() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let viewer = Viewer::start(&repo);
    let port = viewer.port.to_string();
    let run = repo.register(&["serve", "--port", &port]);
    run.refused(2).says("--port").says(&port);
    drop(viewer);
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let run = repo.register(&["serve", "--port", &port.to_string()]);
    run.refused(2).says("--port");
    // The port is asked for by its number.
    drop(other);
    let mut command = repo
        .env
        .register_command(&repo.dir, &["serve", "--port", &port.to_string()]);
    command.env("LC_ALL", "C");
    assert_eq!(Viewer::run(command).port, port);
    for value in ["65536", "-1", "x", "", "80 80"] {
        repo.register(&["serve", "--port", value]).refused(2);
    }
    repo.register(&["serve", "extra"]).refused(2);
    // Outside of a repository.
    repo.env
        .register(&sandbox.path("tmp"), &["serve"])
        .refused(2);
}

// REQ-SERVE-001: "The default port is 7788". The test holds that port, or something else does; both ways the refusal
// shows which one was asked for.
#[test]
fn the_default_port_is_7788() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let held = TcpListener::bind("127.0.0.1:7788");
    let mut started = Started::new(repo.env.register_command(&repo.dir, &["serve"]), b"");
    let start = Instant::now();
    while !started.has_ended() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let is_refused = started.has_ended();
    started.kill();
    let run = started.wait();
    drop(held);
    assert!(
        is_refused,
        "serve took another port, or shared the one that is held"
    );
    run.refused(2).says("7788").says("--port");
}

// REQ-SERVE-001: the transcripts of this machine would be open to the network.
#[test]
fn the_server_listens_on_127_0_0_1_only() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut viewer = Viewer::start(&repo);
    let port = viewer.port;
    let mut others: Vec<IpAddr> = vec!["::1".parse().unwrap()];
    if cfg!(target_os = "linux") {
        // Every address of 127/8 is this machine there, and a server on all addresses would answer.
        others.push("127.0.0.2".parse().unwrap());
    }
    // The address that this machine would use towards another one. Connecting a UDP socket sends nothing; it only
    // chooses the address. 192.0.2.1 and 2001:db8::1 are addresses for documentation.
    for (local, far) in [("0.0.0.0:0", "192.0.2.1:9"), ("[::]:0", "[2001:db8::1]:9")] {
        let own = UdpSocket::bind(local)
            .and_then(|socket| socket.connect(far).and_then(|()| socket.local_addr()));
        match own {
            Ok(address) if !address.ip().is_loopback() && !address.ip().is_unspecified() => {
                others.push(address.ip());
            }
            _ => eprintln!("no address of this machine towards {far}"),
        }
    }
    for address in others {
        let to = SocketAddr::new(address, port);
        let stream = TcpStream::connect_timeout(&to, Duration::from_secs(5));
        assert!(stream.is_err(), "the server is reached at another address");
    }
    viewer.answers_within(NEXT);
}

// --------------------------------------------------------------------------------------------- 10. nothing is logged

// REQ-NFR-006, REQ-SERVE-003: what a person searched for, or a part of a transcript, would stand in a log or on the
// terminal.
#[test]
fn nothing_of_a_request_or_a_transcript_is_logged() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let word = "canarybird";
    let transcript = Transcript::new("my-agent", "run_2").prompt("Sing a songbird song.");
    import(&sandbox, &repo, &transcript);
    let log = |repo: &Repo| std::fs::read(repo.register_dir().join("log")).unwrap_or_default();
    let before = log(&repo);
    let viewer = Viewer::start(&repo);
    let session = session_path("my-agent:run_2");
    view(&viewer, &format!("{session}?find={word}&{word}={word}"));
    view(&viewer, &format!("{session}?find=songbird"));
    for request in [
        viewer.get_page(word),
        viewer.get_page(&format!("?rev={word}")),
        viewer.get_page(&format!("?after={word}")),
        viewer.get_page(&format!("view/session/my-agent:{word}")),
        viewer.get_page("").header("X-Word", word),
        viewer.get_page("").with("Host", word),
        viewer.get_page("").header("Origin", word),
        viewer.get_page("").header("Cookie", word),
        viewer.get(&format!("/{word}/")),
        viewer.get_api(&format!("/commits/{word}")),
        viewer.get_api(&format!("/agent_sessions/my-agent:{word}")),
        viewer
            .get(&format!("/commits/{word}"))
            .header("Authorization", word),
        viewer.get_page("").method(word),
        viewer.post_lookup(format!(r#"{{"shas":["{word}"]}}"#).as_bytes()),
        viewer.post_lookup(word.as_bytes()),
        viewer.get_page("").header("X-Long", &word.repeat(3000)),
    ] {
        let answer = viewer.send(&request);
        // An answer that refuses does not repeat what was asked either: a sentence of it can be copied anywhere.
        if answer.status != 200 {
            answer.hides(word);
        }
    }
    viewer.exchange(format!("{word}\r\n\r\n").as_bytes());
    // Requests that fail inside: the store is away.
    let store = repo.store().path;
    let aside = store.with_extension("aside");
    std::fs::rename(&store, &aside).unwrap();
    viewer.page(&format!("{session}?find={word}"));
    viewer.page(&format!("?rev={word}"));
    viewer.send(&viewer.get("/-/readiness"));
    std::fs::rename(&aside, &store).unwrap();
    let (out, err) = viewer.stop();
    assert_eq!(
        out.lines().count(),
        1,
        "more than one line on standard output"
    );
    for (place, text) in [
        ("standard output", out),
        ("standard error", err),
        ("the log", String::from_utf8_lossy(&log(&repo)).into_owned()),
    ] {
        for word in [word, "songbird"] {
            assert!(!text.contains(word), "{place} holds {word}");
        }
    }
    assert!(log(&repo) == before, "the server wrote into the log");
    assert_eq!(repo.store().find(word), Vec::<String>::new());
}

// ------------------------------------------------------------------------------------------------------- 11. the key

/// Every row of the table of paths but the probes, as (whether it is an endpoint, its method, its path with or without
/// something behind it that exists).
fn rows(commit: &str) -> Vec<(bool, &'static str, String)> {
    let id = session_id(SESSION);
    let none = "f".repeat(40);
    vec![
        (false, "GET", String::new()),
        (false, "GET", "?all=1".to_string()),
        (false, "GET", format!("view/commit/{commit}")),
        (false, "GET", format!("view/commit/{none}")),
        (false, "GET", format!("view/session/{SESSION}")),
        (false, "GET", format!("view/session/{id}?find=issue")),
        (false, "GET", "view/session/my-agent:none".to_string()),
        (false, "GET", "-/assets/viewer.css".to_string()),
        (false, "GET", "nowhere".to_string()),
        (true, "POST", "commits/sessions/lookup".to_string()),
        (true, "GET", format!("commits/{commit}")),
        (true, "GET", format!("commits/{none}")),
        (true, "GET", format!("agent_sessions/{SESSION}")),
        (true, "GET", format!("agent_sessions/{id}")),
        (true, "GET", "agent_sessions/my-agent:none".to_string()),
    ]
}

// REQ-SERVE-003: another user of the machine would read a transcript, or learn which commits and sessions there are.
#[test]
fn without_the_key_every_answer_is_the_same_refusal() {
    let sandbox = Sandbox::new();
    let (repo, other) = (small(&sandbox, "code"), small(&sandbox, "other"));
    let viewer = Viewer::start(&repo);
    let second = Viewer::start(&other);
    assert_ne!(viewer.port, second.port);
    let key = viewer.key();
    let last = if key.ends_with('0') { "1" } else { "0" };
    let first = if key.starts_with('0') { "1" } else { "0" };
    let mut wrong: Vec<(&str, String)> = vec![
        ("the key of the other server", second.key().to_string()),
        ("the start of the key", key[..31].to_string()),
        ("the first digit", key[..1].to_string()),
        ("the end of the key", key[1..].to_string()),
        ("one digit more", format!("{key}0")),
        ("another last digit", format!("{}{last}", &key[..31])),
        ("another first digit", format!("{first}{}", &key[1..])),
        ("32 zeros", "0".repeat(32)),
        ("capital letters", key.to_uppercase()),
    ];
    // A key of digits alone has no other spelling; that happens once in three million runs.
    wrong.retain(|(_, other)| other != key);
    let refusal = viewer.send(&viewer.get("/"));
    refusal.refused(401);
    assert_eq!(refusal.header("WWW-Authenticate"), Some("Bearer"));
    assert!(
        refusal.text().contains("gitregister serve"),
        "it does not say what to do"
    );
    let check = |what: &str, request: &Request| {
        let answer = viewer.send(request);
        let is_same = answer.status == 401
            && answer.headers == refusal.headers
            && (request.method == "HEAD" || answer.body == refusal.body);
        assert!(
            is_same,
            "{} {} with {what}: {}",
            request.method,
            masked(&request.target),
            answer.shown()
        );
    };
    for (is_endpoint, method, path) in rows(&repo.head()) {
        let mut methods = METHODS.to_vec();
        methods.retain(|other| *other != method);
        methods.insert(0, method);
        for method in methods {
            let request = |target: &str| {
                let mut request = viewer.get(target).method(method);
                if method == "POST" {
                    request.body = format!(r#"{{"shas":["{}"]}}"#, repo.head()).into_bytes();
                }
                request
            };
            let bare = format!("/{path}");
            let sep = if path.contains('?') { '&' } else { '?' };
            check("no key", &request(&bare));
            for name in ["key", "token", "access_token"] {
                check(
                    "the key in the query",
                    &request(&format!("{bare}{sep}{name}={key}")),
                );
            }
            for cookie in [
                format!("key={key}"),
                format!("gitregister={key}"),
                key.to_string(),
            ] {
                check(
                    "the key in a cookie",
                    &request(&bare).header("Cookie", &cookie),
                );
            }
            if is_endpoint {
                for (what, wrong) in &wrong {
                    let value = format!("Bearer {wrong}");
                    check(what, &request(&bare).header("Authorization", &value));
                }
                for value in [
                    format!("Basic {key}"),
                    "Basic Z2l0cmVnaXN0ZXI6Z2l0cmVnaXN0ZXI=".to_string(),
                    key.to_string(),
                    "Bearer".to_string(),
                    "Bearer ".to_string(),
                    String::new(),
                ] {
                    check(
                        "another header",
                        &request(&bare).header("Authorization", &value),
                    );
                }
            } else {
                for (what, wrong) in &wrong {
                    check(what, &request(&format!("/{wrong}/{path}")));
                }
                // The key somewhere else in the path is not the first segment.
                check("the key behind", &request(&format!("//{key}/{path}")));
                check("the key behind", &request(&format!("/x/{key}/{path}")));
            }
        }
    }
    // Two bad headers at once, and the key of this server at the other one.
    second.send(&second.get(&format!("/{key}/"))).refused(401);
    second
        .send(
            &second
                .get("/commits/x")
                .header("Authorization", &format!("Bearer {key}")),
        )
        .refused(401);
    // The probes need none and say nothing.
    for name in ["liveness", "readiness"] {
        let answer = viewer.send(&viewer.get(&format!("/-/{name}")));
        assert_eq!(answer.is(200).text().trim_end(), "ok");
    }
}

// REQ-SERVE-003, REQ-SERVE-001: a page would hold the key, or have a link that leads out of the viewer or nowhere.
#[test]
fn every_link_and_form_leads_to_a_page_under_the_key() {
    let sandbox = Sandbox::new();
    let (repo, ids) = history(&sandbox, "code", 60);
    let mut transcript = Transcript::new("my-agent", "run_1");
    for n in 0..230 {
        transcript = transcript
            .prompt(&format!("word {n}"))
            .shell("true", "word");
    }
    import(&sandbox, &repo, &transcript);
    let mut records: Vec<(String, Vec<u8>)> =
        ids[..52].iter().map(|id| agent_link(id, SESSION)).collect();
    records.push(agent_link(&ids[0], "my-agent:other"));
    repo.store().add_records(&records);
    let viewer = Viewer::start(&repo);
    let key = viewer.key().to_string();
    let mut waiting = vec![
        format!("/{key}/"),
        format!("/{key}/{}", session_path(SESSION)),
    ];
    let mut seen: BTreeSet<String> = waiting.iter().cloned().collect();
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    let mut count = 0;
    // Enough to come to every kind of page. The commits are many of one kind, so only some of them are asked for.
    let mut commits = 0;
    while let Some(target) = waiting.pop() {
        if count == 90 {
            break;
        }
        if target.contains("/view/commit/") {
            commits += 1;
            if commits > 12 {
                continue;
            }
        }
        count += 1;
        // `follow` checks the status, the headers, the links, and that the key is nowhere in the answer.
        let page = follow(&viewer, &target);
        kinds.insert(match &target {
            target if target.contains("after=") => "a later page of commits",
            target if target.contains("all=1") => "all commits",
            target if target.contains("/view/commit/") => "a commit",
            target if target.contains("at=") => "a match",
            target if target.contains("find=word") => "a search",
            target if target.contains("page=") => "a page of a log",
            target if target.contains("kind=") => "a filter",
            target if target.contains("/view/session/my-agent:") => "a session by its key",
            target if target.contains("/view/session/") => "a session by its ID",
            _ => "the first page",
        });
        let mut found = page.links();
        for form in page.forms() {
            found.push(form.target(&[]));
            found.push(form.target(&[("kind", &["prompt"])]));
            found.push(form.target(&[("find", &["word 1"])]));
        }
        for target in found {
            assert!(
                target.starts_with(&format!("/{key}/")),
                "a link that leads away"
            );
            if seen.insert(target.clone()) {
                waiting.insert(waiting.len() / 2, target);
            }
        }
    }
    let expected = [
        "a commit",
        "a filter",
        "a later page of commits",
        "a match",
        "a page of a log",
        "a search",
        "a session by its ID",
        "a session by its key",
        "all commits",
        "the first page",
    ];
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), expected);
    // The one style sheet embeds the four Blood fonts and loads nothing from the network.
    let sheet = viewer.page("-/assets/viewer.css");
    let kind = sheet.is(200).header("Content-Type").unwrap_or_default();
    assert!(kind.starts_with("text/css"), "{kind}");
    let text = sheet.text();
    let (notice, css) = text.strip_prefix("/*\n").unwrap().split_once("*/").unwrap();
    assert!(notice.contains("Copyright 2026 The Blood Project Authors"));
    assert!(notice.contains("SIL OPEN FONT LICENSE Version 1.1"));
    assert_eq!(
        css.matches("url(\"data:font/woff2;base64,d09GMg").count(),
        4
    );
    let rules = css.to_ascii_lowercase();
    assert_eq!(rules.matches("url(").count(), 4);
    for forbidden in ["@import", "http:", "https:"] {
        assert!(!rules.contains(forbidden), "{forbidden}");
    }
}

// REQ-SERVE-003: a key that is written somewhere, or that comes again, would be worth something after the run.
#[test]
fn the_key_is_written_nowhere_and_is_another_one_each_time() {
    let sandbox = Sandbox::new();
    let repo = small(&sandbox, "code");
    let mut keys = BTreeSet::new();
    for _ in 0..5 {
        let viewer = Viewer::start(&repo);
        for (_, request) in good_requests(&viewer, &repo.head()) {
            viewer.send(&request).is(200);
        }
        viewer.page("nowhere").is(404);
        viewer.page("?rev=nope");
        viewer.send(&viewer.get("/"));
        let key = viewer.key().to_string();
        let find = |key: &str| files_with(&sandbox.path("."), key);
        assert_eq!(
            find(&key),
            Vec::<String>::new(),
            "files with the key, while it runs"
        );
        let line = viewer.line.clone();
        let (out, err) = viewer.stop();
        assert_eq!(
            find(&key),
            Vec::<String>::new(),
            "files with the key, afterwards"
        );
        assert_eq!(repo.store().find(&key), Vec::<String>::new());
        assert!(!err.contains(&key), "standard error holds the key");
        // The one place where it stands is the line that was printed, once.
        assert!(out == line && out.matches(&key).count() == 1);
        // No digit of it is the same in every run, as in a number that counts.
        assert!(keys.insert(key), "a key came a second time");
    }
    let keys: Vec<&[u8]> = keys.iter().map(|key| key.as_bytes()).collect();
    let fixed = (0..32).filter(|n| keys.iter().all(|key| key[*n] == keys[0][*n]));
    assert!(fixed.count() < 6, "a part of the key does not change");
}
