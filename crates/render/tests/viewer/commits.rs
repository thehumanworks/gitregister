//! The page of commits and the page of a commit.

use register_adapters::Moment;
use register_core::http::List;
use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::query::{CommitAnswer, NamedSession, commit_sessions};
use register_core::record::{
    Evidence, Link, LinkKind, Provider, SessionBody, SessionParts, Stats, StatsParts, Void,
    derive_prompt, derive_title,
};
use register_render::html::viewer::{
    Author, Commit, Commits, Known, Linked, commit_page, commits_page,
};

use super::support::{adapters, visible};
use super::*;

const KEY: &str = "claude-code:run_1";
const AT: u64 = 1_766_430_000;
const TIME: &str = "<time datetime=\"2025-12-22T19:00:00Z\">2025-12-22 19:00:00 UTC</time>";

fn id(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

/// A session of 65 seconds that began with this prompt.
fn manifest(session: &str, title: Option<&str>, prompt: &str) -> Manifest {
    let session = key(session);
    let header = register_adapters::facts(
        register_adapters::Format::GenericJsonl,
        adapters::HEADER.as_bytes(),
        register_adapters::Limits::TRANSCRIPT,
    );
    let some = adapters::manifest(&header.unwrap()).body().clone();
    let body = SessionBody::new(SessionParts {
        parent: None,
        provider: Provider::new(
            session.provider(),
            Some("some-agent"),
            None,
            Some("model-1"),
            None,
        )
        .unwrap(),
        session,
        started: Some(at(AT - 65)),
        ended: at(AT),
        stats: Stats::new(StatsParts {
            prompts: 1,
            responses: 2,
            tools: 3,
            redactions: 0,
            tokens: None,
        })
        .unwrap(),
        transcript: some.transcript().clone(),
        replaces: Vec::new(),
        scope: some.scope(),
    });
    let prompt = derive_prompt(prompt);
    Manifest::with_prompt(body.unwrap(), title.map(str::to_string), prompt).unwrap()
}

fn link(session: &str, kind: LinkKind, tags: &[&str], origin: Option<CommitId>) -> Body {
    let evidence = tags.iter().map(|tag| Evidence::parse(tag).unwrap());
    let after = Vec::new();
    let evidence = evidence.collect();
    let link = Link::new(id('1'), key(session), kind, evidence, origin, after, at(AT));
    Body::Link(link.unwrap())
}

fn ledger(bodies: Vec<Body>) -> Ledger {
    let mut ledger = Ledger::new();
    for body in bodies {
        assert!(ledger.insert(Record::new(body).unwrap()));
    }
    ledger
}

/// What a ledger with these records says of the first commit.
fn answer(bodies: Vec<Body>) -> CommitAnswer {
    commit_sessions(&ledger(bodies), &id('1'), true)
}

fn here(subject: &str) -> Known<'_> {
    Known::Here { subject }
}

fn commit<'a>(answer: &'a CommitAnswer, known: Known<'a>, content: Content<'a>) -> Commit<'a> {
    let sessions = answer.sessions.iter();
    Commit {
        id: &answer.commit,
        known,
        author: matches!(known, Known::Here { .. }).then(|| Author {
            name: "A Person <a@b.example>",
            at: Moment::from_seconds(AT),
        }),
        sessions: sessions
            .map(|session| Linked { session, content })
            .collect(),
        withdrawn: 0,
        named: &[],
        names_more: false,
        newer_format: answer.newer_format,
    }
}

fn one(commit: &Commit<'_>, register: Register) -> String {
    let mut out = String::new();
    commit_page(commit, register, &mut out).unwrap();
    out
}

fn list(query: &str, commits: &[Commit<'_>], has_more: bool) -> String {
    let mut out = String::new();
    let page = Commits {
        list: &List::parse(query).unwrap(),
        commits,
        has_more,
        is_cut: false,
    };
    commits_page(&page, Register::default(), &mut out).unwrap();
    out
}

fn fact(name: &str, says: &str) -> String {
    format!("<div><dt>{name}</dt><dd>{says}</dd></div>\n")
}

// REQ-SERVE-001: subject, author, date, and each session as `show` has it.
#[test]
fn a_commit_has_its_sessions() {
    let first = manifest(
        KEY,
        Some("A <title>"),
        "the\nfirst & only\nprompt\nin four lines",
    );
    let answer = answer(vec![
        link(KEY, LinkKind::Agent, &["env:claude-code", "files:2"], None),
        Body::Session(first.entry().clone()),
    ]);
    let commit = commit(&answer, here("Fix a < b"), Content::Here(&first));
    let page = one(&commit, Register::default());
    assert!(page.contains("<title>Fix a &lt; b</title>"));
    assert!(page.contains("<h1><bdi>Fix a &lt; b</bdi></h1>"));
    for (name, says) in [
        (
            "Commit",
            format!("<code dir=\"auto\">{}</code>", "1".repeat(40)),
        ),
        (
            "Author",
            "<code dir=\"auto\">A Person &lt;a@b.example&gt;</code>".to_string(),
        ),
        ("Date", TIME.to_string()),
    ] {
        assert!(page.contains(&fact(name, &says)), "{name}: {page}");
    }
    let session = [
        format!(
            "<section>\n<h3><a href=\"../../view/session/{}\">{KEY}</a></h3>\n",
            key(KEY).id().as_str()
        ),
        format!(
            "<p class=\"about\"><code dir=\"auto\">some-agent</code> <code dir=\"auto\">model-1</code>, ended {TIME}, steps: 6 (1 prompt, 3 tool calls, 2 responses) in 1 min 5 s</p>\n<dl>\n"
        ),
        fact("Link", "agent: the committing process had the agent's marker (env:claude-code)"),
        fact("Link", "agent: the session edited 2 files of the commit (files:2)"),
        fact("Transcript", "here"),
        fact("Title", "<code dir=\"auto\">A &lt;title&gt;</code>"),
        fact(
            "Prompt",
            "<pre dir=\"auto\">\nthe\nfirst &amp; only\nprompt</pre>\n(14 bytes left out)",
        ),
        "</dl>\n</section>\n</main>\n".to_string(),
    ]
    .concat();
    assert!(page.contains(&session), "{page}\n\n{session}");
    // The list says the same, below a link to the commit.
    let commits = list("", &[commit], false);
    let session = session.replace("href=\"../../", "href=\"./");
    assert!(commits.contains(session.trim_end_matches("</main>\n")));
    // Every address of the list starts at the first page, which is the list itself.
    assert_eq!(commits.matches("=\"./").count(), 5, "{commits}");
    assert!(!commits.contains("=\"../") && !commits.contains("=\"/"));
    assert!(commits.contains("<link rel=\"stylesheet\" href=\"./-/assets/viewer.css\">\n"));
    let heading = format!(
        "<article class=\"commit\">\n<h2><a href=\"./view/commit/{}\">{}</a> <bdi>Fix a &lt; b</bdi></h2>\n",
        "1".repeat(40),
        "1".repeat(12)
    );
    assert!(commits.contains(&heading), "{commits}");
}

// REQ-SERVE-001: the start of the prompt is that of `show`, and a title that was made from it is left out.
#[test]
fn a_prompt_is_cut_as_in_show() {
    let bytes = |count| "x".repeat(count);
    let cases = [
        ("a\nb\nc".to_string(), "a\nb\nc".to_string(), 0),
        ("a\nb\nc\nd".to_string(), "a\nb\nc".to_string(), 2),
        (bytes(240), bytes(240), 0),
        (bytes(241), bytes(240), 1),
        (bytes(239) + "\u{e9}", bytes(239), 2),
        (bytes(238) + "\u{e9}", bytes(238) + "\u{e9}", 0),
        (bytes(3_000), bytes(240), 2_760),
        ("a\n \n \n \nb".to_string(), "a".to_string(), 8),
    ];
    for (prompt, text, left_out) in cases {
        let title = derive_title(&prompt);
        let first = manifest(KEY, title.as_deref(), &prompt);
        let answer = answer(vec![
            link(KEY, LinkKind::Agent, &["tool-commit"], None),
            Body::Session(first.entry().clone()),
        ]);
        let page = one(
            &commit(&answer, here("x"), Content::Here(&first)),
            Register::default(),
        );
        let cut = match left_out {
            0 => String::new(),
            1 => "(1 byte left out)".to_string(),
            more => format!("({} bytes left out)", support::grouped(more)),
        };
        let wanted = fact(
            "Prompt",
            &format!("<pre dir=\"auto\">\n{text}</pre>\n{cut}"),
        );
        assert!(page.contains(&wanted), "{prompt:?}: {page}");
        assert!(!page.contains("<dt>Title</dt>"));
    }
    // Without a prompt there is a title alone.
    let first = manifest(KEY, Some("By hand"), "");
    let answer = answer(vec![
        link(KEY, LinkKind::Agent, &["tool-commit"], None),
        Body::Session(first.entry().clone()),
    ]);
    let page = one(
        &commit(&answer, here("x"), Content::Here(&first)),
        Register::default(),
    );
    assert!(page.contains(&fact("Title", "<code dir=\"auto\">By hand</code>")));
    assert!(!page.contains("<dt>Prompt</dt>"));
}

// REQ-SERVE-001, REQ-LINK-006: each tag of FORMATS section 3.1 has the words that `show` has for it.
#[test]
fn every_tag_has_the_words_of_show() {
    use LinkKind::{Agent, Assisted, Derived, Manual, Rewritten};
    let cases: [(LinkKind, &str, &str); 14] = [
        (
            Agent,
            "env:claude-code",
            "agent: the committing process had the agent's marker",
        ),
        (
            Agent,
            "tool-commit",
            "agent: heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID",
        ),
        (
            Assisted,
            "files:1",
            "assisted: the session edited 1 file of the commit",
        ),
        (
            Assisted,
            "files:12345",
            "assisted: the session edited 12,345 files of the commit",
        ),
        (
            Assisted,
            "files:99998",
            "assisted: the session edited 99,998 files of the commit",
        ),
        (
            Assisted,
            "files:99999",
            "assisted: the session edited 99,999 or more files of the commit",
        ),
        (
            Rewritten,
            "rewrite:amend",
            "rewritten: copied from 222222222222, which was amended",
        ),
        (
            Rewritten,
            "rewrite:rebase",
            "rewritten: copied from 222222222222, which was rebased",
        ),
        (
            Derived,
            "trailer",
            "derived: the commit message names the session",
        ),
        (
            Derived,
            "forge:github:7",
            "derived: copied from 222222222222 through pull request 7 on GitHub",
        ),
        (
            Derived,
            "forge:gitlab:7",
            "derived: copied from 222222222222 through merge request 7 on GitLab",
        ),
        (
            Derived,
            "patch-id",
            "derived: copied from 222222222222, which has an equal patch",
        ),
        (
            Derived,
            "range",
            "derived: copied from 222222222222, one of the commits that a person named",
        ),
        (Manual, "", "manual: linked by hand"),
    ];
    for (kind, tag, words) in cases {
        let origin = words.contains("copied from").then(|| id('2'));
        let tags = [tag];
        let tags = if tag.is_empty() { &[][..] } else { &tags };
        let answer = answer(vec![link(KEY, kind, tags, origin)]);
        let page = one(
            &commit(&answer, here("x"), Content::NotHere),
            Register::default(),
        );
        let tag = if tag.is_empty() {
            String::new()
        } else {
            format!(" ({tag})")
        };
        let wanted = fact("Link", &format!("{words}{tag}"));
        assert!(page.contains(&wanted), "{wanted} in {page}");
        assert_eq!(page.matches("<dt>Link</dt>").count(), 1);
    }
    let scanned = answer(vec![link(KEY, Agent, &["tool-commit", "scan"], None)]);
    let page = one(
        &commit(&scanned, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(page.contains(&fact("Link", "agent: found afterwards by a scan (scan)")));
}

// REQ-SERVE-001: a session that was never captured is there with its link, and one that is not here with the ledger's word.
#[test]
fn a_session_without_a_transcript_is_listed() {
    let unknown = answer(vec![link(KEY, LinkKind::Agent, &["tool-commit"], None)]);
    let page = one(
        &commit(&unknown, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(page.contains(&fact("Transcript", "never captured")));
    assert!(!page.contains("class=\"about\""));

    let first = manifest(KEY, Some("made-up"), "made-up");
    let known = answer(vec![
        link(KEY, LinkKind::Agent, &["tool-commit"], None),
        Body::Session(first.entry().clone()),
    ]);
    let page = one(
        &commit(&known, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(page.contains(&fact("Transcript", "not here: this clone does not have it")));
    assert!(page.contains("steps: 6 (1 prompt, 3 tool calls, 2 responses) in 1 min 5 s"));
    assert!(!page.contains("made-up"));
}

// REQ-SERVE-001, REQ-NFR-007
#[test]
fn what_is_special_about_a_session_is_said() {
    let titles = ["a", "b", "c"].map(|title| manifest(KEY, Some(title), ""));
    let mut bodies = vec![link(KEY, LinkKind::Agent, &["tool-commit"], None)];
    bodies.extend(titles.iter().map(|one| Body::Session(one.entry().clone())));
    let mut diverged = answer(bodies);
    let newer = "<p>also recorded by a newer gitregister: update to see everything</p>\n";
    let page = one(
        &commit(&diverged, here("x"), Content::NotHere),
        Register::default(),
    );
    let facts = session_facts(
        &ledger(
            titles
                .iter()
                .map(|one| Body::Session(one.entry().clone()))
                .collect(),
        ),
        &key(KEY),
    );
    let register_core::query::Standing::Current(current) = facts.standing else {
        panic!("no current snapshot");
    };
    let shown = &current.shown.as_str()[..12];
    let words = format!("3 current captures; this is <code dir=\"auto\">{shown}</code>");
    assert!(page.contains(&fact("Diverged", &words)), "{page}");
    assert!(!page.contains(newer));

    diverged.sessions[0].facts.newer_format = true;
    let page = one(
        &commit(&diverged, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(page.contains(&format!("</dl>\n{newer}</section>\n</main>")));
    diverged.sessions[0].facts.newer_format = false;
    diverged.newer_format = true;
    let page = one(
        &commit(&diverged, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(page.contains(&format!("</section>\n{newer}</main>")));
}

// REQ-SERVE-001
#[test]
fn withdrawals_are_said() {
    let void = Record::new(Body::Void(Void::new(id('1'), key(KEY), at(AT)))).unwrap();
    let by_hook = || link(KEY, LinkKind::Agent, &["tool-commit"], None);
    let withdrawn = answer(vec![by_hook(), void.body().clone()]);
    let page = one(
        &commit(&withdrawn, here("x"), Content::NotHere),
        Register::default(),
    );
    assert!(
        page.contains(&fact("Link", &format!("withdrawn at {TIME}"))),
        "{page}"
    );
    assert_eq!(page.matches("<dt>Link</dt>").count(), 1);

    let again = Link::new(
        id('1'),
        key(KEY),
        LinkKind::Manual,
        Vec::new(),
        None,
        vec![void.id().clone()],
        at(AT + 1),
    );
    let again = answer(vec![
        by_hook(),
        void.body().clone(),
        Body::Link(again.unwrap()),
    ]);
    let page = one(
        &commit(&again, here("x"), Content::NotHere),
        Register::default(),
    );
    let words = format!("at {TIME}, and linked again by hand afterwards");
    assert!(page.contains(&fact("Withdrawn", &words)), "{page}");
    assert!(page.contains(&fact("Link", "manual: linked by hand")));
    assert!(!page.contains("withdrawn at"));

    // When they were not asked for, their number is said.
    let nothing = answer(Vec::new());
    for (count, words) in [
        (0, "no sessions linked".to_string()),
        (
            1,
            "no sessions linked: 1 was withdrawn, and 'git register show --all' shows it".into(),
        ),
        (
            1_234,
            "no sessions linked: 1,234 were withdrawn, and 'git register show --all' shows them"
                .into(),
        ),
    ] {
        let commit = Commit {
            withdrawn: count,
            ..commit(&nothing, here("x"), Content::NotHere)
        };
        let page = one(&commit, Register::default());
        assert!(
            page.contains(&format!("<h2>Sessions</h2>\n<p>{words}</p>\n</main>")),
            "{page}"
        );
    }
    // Beside a session that is linked nobody needs it.
    let linked = answer(vec![by_hook()]);
    let commit = Commit {
        withdrawn: 1,
        ..commit(&linked, here("x"), Content::NotHere)
    };
    assert!(!one(&commit, Register::default()).contains("withdrawn"));
}

// REQ-SERVE-001, REQ-QUERY-001: the sessions that only the message names, as `show` says them. One that is recorded has a page.
#[test]
fn sessions_that_only_the_message_names() {
    let nothing = answer(Vec::new());
    let keys = [KEY, "codex:other"].map(|key| SessionKey::new(key).unwrap());
    let [recorded, unknown] = keys.map(|key| NamedSession {
        has_entry: key.as_str() == KEY,
        key,
    });
    let first = format!(
        "<p><a href=\"../../view/session/{}\">{KEY}</a>: named in the message, not recorded</p>\n",
        recorded.key.id().as_str()
    );
    let second = "<p>codex:other: named in the message, not recorded</p>\n".to_string();
    let command = format!(
        "<p>'git register resolve {} --write' records",
        "1".repeat(40)
    );
    let more = "<p>the message names more sessions than are read</p>\n";
    let both = [recorded, unknown];
    for (named, names_more, expected) in [
        (&both[..0], false, String::new()),
        (&both[..1], false, format!("{first}{command} it</p>\n")),
        (
            &both[..],
            true,
            format!("{first}{second}{command} them</p>\n{more}"),
        ),
    ] {
        let commit = Commit {
            named,
            names_more,
            ..commit(&nothing, here("x"), Content::NotHere)
        };
        let page = one(&commit, Register::default());
        let whole = format!("<p>no sessions linked</p>\n{expected}</main>");
        assert!(page.contains(&whole), "{page}");
        let expected = expected.replace("href=\"../../", "href=\"./");
        assert!(list("", &[commit], false).contains(&expected));
    }
}

// REQ-SERVE-001: a commit that a link names and this clone lacks has a page all the same.
#[test]
fn a_commit_that_is_not_here_is_said_to_be_that() {
    let answer = answer(Vec::new());
    let full = "1".repeat(40);
    for (known, words) in [
        (Known::Unread, "(its message is too large to be read)"),
        (Known::Absent, "(not in this clone)"),
        (
            Known::NotAsked,
            "(not looked up: this Git would fetch it if it is not in this clone)",
        ),
        (here(""), "(no subject line)"),
        (here(" \t"), "(no subject line)"),
    ] {
        let page = one(
            &commit(&answer, known, Content::NotHere),
            Register::default(),
        );
        assert!(page.contains(&format!("<title>{full}</title>")), "{page}");
        assert!(page.contains(&format!("<h1>{words}</h1>")), "{page}");
        let is_here = matches!(known, Known::Here { .. });
        assert_eq!(page.contains("<dt>Author</dt>"), is_here);
        assert_eq!(page.contains("<dt>Date</dt>"), is_here);
    }
    let undated = Commit {
        author: Some(Author { name: "", at: None }),
        ..commit(&answer, here("x"), Content::NotHere)
    };
    let page = one(&undated, Register::default());
    assert!(page.contains(&fact("Author", "(empty)")));
    assert!(!page.contains("<dt>Date</dt>"));
}

// REQ-SERVE-001: the links of the list keep what was asked for, and lead on only when there is more.
#[test]
fn the_list_of_commits_has_links() {
    let answers = ['1', '2'].map(|digit| commit_sessions(&Ledger::new(), &id(digit), false));
    let commits = answers
        .each_ref()
        .map(|answer| commit(answer, here("x"), Content::NotHere));
    let more = "Show the commits without sessions too";
    let fewer = "Leave out the commits without sessions";
    let last = "2".repeat(40);
    let after = "3".repeat(40);
    let cases = [
        // The query, whether there is more; the link of the head, the newest and the older commits.
        (String::new(), false, "./?all=1", more, None, None),
        (
            String::new(),
            true,
            "./?all=1",
            more,
            None,
            Some(format!("./?after={last}")),
        ),
        ("all=1".to_string(), false, "./", fewer, None, None),
        (
            format!("rev=a%22b&all=1&after={after}"),
            true,
            "./?rev=a%22b",
            fewer,
            Some("./?rev=a%22b&amp;all=1"),
            Some(format!("./?rev=a%22b&amp;after={last}&amp;all=1")),
        ),
        (
            format!("after={after}"),
            false,
            "./?all=1",
            more,
            Some("./"),
            None,
        ),
    ];
    for (query, has_more, head, words, newest, older) in cases {
        let page = list(&query, &commits, has_more);
        let place = [1, 2].map(|digit| page.find(&digit.to_string().repeat(40)));
        assert!(place[0].is_some() && place[0] < place[1]);
        assert!(
            page.contains(&format!("<p><a href=\"{head}\">{words}</a></p>")),
            "{page}"
        );
        let link = |href: &str, words: &str| format!("<a href=\"{href}\">{words}</a>\n");
        let newest = newest.map(|href| link(href, "Newest commits"));
        let older = older.map(|href| link(&href, "Older commits"));
        let links = [newest, older].into_iter().flatten().collect::<String>();
        let nav = "<nav class=\"pages\">\n";
        if links.is_empty() {
            assert!(!page.contains(nav));
        } else {
            assert!(page.contains(&format!("{nav}{links}</nav>\n")), "{page}");
        }
        let heading = if query.contains("all=1") {
            "Commits"
        } else {
            "Commits with sessions"
        };
        assert!(page.contains(&format!("<title>{heading}</title>")));
        assert!(page.contains(&format!("<h1>{heading}</h1>")));
        let from = "<p>From <code dir=\"auto\">a\"b</code></p>";
        assert_eq!(page.contains(from), query.contains("rev"));
    }
    let bytes = list("rev=%ff%3Cb%3E", &commits, false);
    assert!(bytes.contains("<p>From <code dir=\"auto\">\u{fffd}&lt;b&gt;</code></p>"));
}

// REQ-SERVE-001: an empty repository, and the end of a list.
#[test]
fn a_list_without_commits_says_so() {
    let after = format!("after={}", "3".repeat(40));
    for (query, words) in [
        ("", "No commit has a session."),
        ("all=1", "No commits."),
        (&after, "No more commits."),
    ] {
        // There is no commit after which more could come.
        for has_more in [false, true] {
            let page = list(query, &[], has_more);
            assert!(
                page.contains(&format!("<main>\n<p>{words}</p>\n</main>")),
                "{page}"
            );
            assert!(!page.contains("Older commits"));
        }
    }
    let answer = answer(Vec::new());
    let page = list("", &[commit(&answer, here("x"), Content::NotHere)], false);
    assert!(!page.contains("<p>No "));
}

// REQ-SERVE-001, REQ-NFR-007, REQ-NFR-009: each page says what waits, and that something is unknown.
#[test]
fn a_page_says_what_it_lacks() {
    let answer = answer(Vec::new());
    let commit = commit(&answer, here("x"), Content::NotHere);
    let pages = |register: Register, is_cut: bool| {
        let mut commits = String::new();
        let page = Commits {
            list: &List::default(),
            commits: &[],
            has_more: false,
            is_cut,
        };
        commits_page(&page, register, &mut commits).unwrap();
        let case = prompts(&["x"]);
        let mut session = String::new();
        let page = SessionPage {
            facts: &facts(&case.manifest),
            content: Content::NotHere,
            links: Links::NotRead,
            started: Some(0),
            view: &View::default(),
            register,
        };
        session_page(&page, None::<std::iter::Empty<Entry>>, &mut session).unwrap();
        [commits, one(&commit, register), session]
    };
    let waits = "of is not on this page, because the viewer only reads. Run 'git register status' to see what waits.</p>";
    let unknown = "<p>The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.</p>";
    for (waiting, words) in [
        (0, None),
        (1, Some("<p>1 event waits, and what it tells ")),
        (2, Some("<p>2 events wait, and what they tell ")),
        (1_234, Some("<p>1,234 events wait, and what they tell ")),
    ] {
        for has_unknown_classes in [false, true] {
            let register = Register {
                waiting,
                has_unknown_classes,
            };
            for page in pages(register, false) {
                assert_eq!(page.contains(waits), words.is_some());
                assert!(
                    words.is_none_or(|words| page.contains(&format!("{words}{waits}"))),
                    "{page}"
                );
                assert_eq!(page.contains(unknown), has_unknown_classes);
                assert!(page.ends_with("</footer>\n</body>\n</html>\n"));
                assert!(!page.contains("shallow"));
            }
        }
    }
    let shallow = &pages(Register::default(), true)[0];
    assert!(shallow.contains(
        "<p>This clone is shallow: only those of the commits that are here are listed.</p>"
    ));
}

// REQ-NFR-008: a subject and an author come from anybody.
#[test]
fn a_hostile_commit_is_text() {
    let hostile = "</bdi></title><script>x</script>\"&\u{202e}\u{1b}";
    let first = manifest("a:..-", Some("<b>\u{202e}"), "</pre><script>");
    let answer = answer(vec![
        link("a:..-", LinkKind::Agent, &["tool-commit"], None),
        Body::Session(first.entry().clone()),
    ]);
    let commit = Commit {
        author: Some(Author {
            name: hostile,
            at: None,
        }),
        ..commit(&answer, here(hostile), Content::Here(&first))
    };
    let page = one(&commit, Register::default());
    let commits = list("", &[commit], false);
    let shown = format!("text {}", visible(hostile));
    for (page, times) in [(&page, 3), (&commits, 1)] {
        let events = events(page);
        assert_eq!(
            events.iter().filter(|event| **event == shown).count(),
            times
        );
        assert!(events.contains(&"text \n</pre><script>".to_string()));
        assert!(events.contains(&"text <b>\\u{202e}".to_string()));
        assert_eq!(inert::problem(&events), None);
    }
    assert!(SessionId::new(&key("a:..-").id().as_str()[1..]).is_none());
}

/// Has room for a number of bytes.
struct Room(usize);

impl std::fmt::Write for Room {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 = self.0.checked_sub(text.len()).ok_or(std::fmt::Error)?;
        Ok(())
    }
}

// REQ-SERVE-001: an output that ends early is an error, wherever that is.
#[test]
fn an_error_of_the_output_ends_the_writing() {
    let titles = ["a", "b"].map(|title| manifest(KEY, Some(title), "a\nb\nc\nd"));
    let mut bodies = vec![link(KEY, LinkKind::Agent, &["tool-commit"], None)];
    bodies.extend(titles.iter().map(|one| Body::Session(one.entry().clone())));
    let mut answer = answer(bodies);
    answer.newer_format = true;
    answer.sessions[0].facts.newer_format = true;
    let commit = commit(&answer, here("x\"&"), Content::Here(&titles[0]));
    let register = Register {
        waiting: 2,
        has_unknown_classes: true,
    };
    let after = "3".repeat(40);
    let commits = Commits {
        list: &List::parse(&format!("rev=x&after={after}")).unwrap(),
        commits: std::slice::from_ref(&commit),
        has_more: true,
        is_cut: true,
    };
    let ends_early = |write: &dyn Fn(&mut Room) -> std::fmt::Result, size: usize| {
        assert!((0..size).all(|room| write(&mut Room(room)).is_err()));
        assert!(write(&mut Room(size)).is_ok());
    };
    let size = one(&commit, register).len();
    ends_early(&|out| commit_page(&commit, register, out), size);
    let mut page = String::new();
    commits_page(&commits, register, &mut page).unwrap();
    ends_early(&|out| commits_page(&commits, register, out), page.len());

    let mut entries = vec![entry(Kind::Prompt); 200];
    entries.push(support::hostile_entry(&mut support::Rng::new(1), 4));
    let case = case(Some(entries));
    let known = facts(&case.manifest);
    let view = View::parse("kind=prompt&kind=tool&kind=response&find=%22&page=2").unwrap();
    let session = SessionPage {
        facts: &known,
        content: Content::Here(&case.manifest),
        links: Links::Whole(&case.links),
        started: Some(2),
        view: &view,
        register,
    };
    let entries = || case.entries.clone().map(Vec::into_iter);
    let mut page = String::new();
    session_page(&session, entries(), &mut page).unwrap();
    ends_early(&|out| session_page(&session, entries(), out), page.len());
}
