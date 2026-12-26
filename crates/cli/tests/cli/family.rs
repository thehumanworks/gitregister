//! What the queries say of a session and of those that it started (REQ-CAPTURE-010).

use register_core::json::Json;
use register_core::record::{Body, Record, Scope, SessionBody, SessionEntry, SessionParts};

use crate::Fixture;
use crate::recorded::{key, transcript};

const MAIN: &str = "codex:main";
const ONE: &str = "codex:one";
const TWO: &str = "codex:two";
const THREE: &str = "codex:three";

/// A transcript of a session that `parent` started.
pub fn started_by(parent: &str, session: &str, prompt: &str, minutes: u64) -> String {
    let (_, native) = parent.split_once(':').unwrap();
    let header = "\"model\":\"m-1\"";
    let with_parent = format!("{header},\"parent\":\"{native}\"");
    let whole = transcript(session, prompt, minutes);
    assert!(whole.contains(header));
    whole.replacen(header, &with_parent, 1)
}

/// A session with two sub-sessions, one of which started a third. All of them worked on `HEAD`, and two on `HEAD~1`.
fn fixture() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.record(MAIN, "Do it", 4);
    fixture.imported(&started_by(MAIN, ONE, "The first half", 3));
    fixture.imported(&started_by(MAIN, TWO, "The second half", 2));
    fixture.imported(&started_by(ONE, THREE, "Only read", 1));
    for session in [MAIN, ONE, TWO, THREE] {
        fixture.ok(&["link", "HEAD", session]);
    }
    fixture.ok(&["link", "HEAD~1", MAIN]);
    fixture.ok(&["link", "HEAD~1", ONE]);
    fixture
}

/// Of each session of a document, in its order: the key, the key and ID of `parent`, and `started`.
type Said = Vec<(String, Option<(String, String)>, Option<u64>)>;

fn said(sessions: &Json) -> Said {
    let text = |json: &Json, name: &str| json.get(name).unwrap().as_str().unwrap().to_string();
    let sessions = sessions.as_array().unwrap().iter();
    let one = |session: &Json| {
        let parent = session.get("parent");
        let parent = parent.map(|parent| {
            assert_eq!(parent.as_object().unwrap().len(), 2);
            (text(parent, "key"), text(parent, "id"))
        });
        let started = session.get("started").map(|count| count.as_u64().unwrap());
        (text(session, "key"), parent, started)
    };
    sessions.map(one).collect()
}

fn is(session: &str, parent: Option<&str>, started: u64) -> Said {
    let id = |parent: &str| key(parent).id().as_str().to_string();
    let parent = parent.map(|parent| (parent.to_string(), id(parent)));
    vec![(session.to_string(), parent, Some(started))]
}

/// The same in a document that was not made from every session, so that none has `started`.
fn uncounted(said: Said) -> Said {
    let said = said.into_iter();
    said.map(|(key, parent, _)| (key, parent, None)).collect()
}

impl Fixture {
    fn listed(&self, arguments: &[&str]) -> Said {
        let all = [&["sessions", "--json"], arguments].concat();
        said(self.run(&all).json().get("sessions").unwrap())
    }

    fn shown(&self, arguments: &[&str]) -> Said {
        let json = self.run(&[&["show", "--json"], arguments].concat()).json();
        let commits = json.get("commits").unwrap().as_array().unwrap();
        said(commits[0].get("sessions").unwrap())
    }
}

// REQ-CAPTURE-010, REQ-QUERY-005, REQ-QUERY-006, FORMATS section 8
#[test]
fn the_list_shows_who_started_whom() {
    let fixture = fixture();
    let expected = "\
codex:main   codex m-1  2026-09-28 12:57 UTC  2 steps  2 commits  here  started 2 sessions                        Do it
codex:one    codex m-1  2026-09-28 12:56 UTC  2 steps  2 commits  here  started by codex:main, started 1 session  The first half
codex:two    codex m-1  2026-09-28 12:55 UTC  2 steps  1 commit   here  started by codex:main                     The second half
codex:three  codex m-1  2026-09-28 12:54 UTC  2 steps  1 commit   here  started by codex:one                      Only read
";
    let out = fixture.ok(&["sessions"]);
    assert!(out == expected, "\n{out}\n{expected}");
    let (main, one) = (is(MAIN, None, 2), is(ONE, Some(MAIN), 1));
    let (two, three) = (is(TWO, Some(MAIN), 0), is(THREE, Some(ONE), 0));
    let all = [main, one, two, three].concat();
    assert_eq!(fixture.listed(&[]), all);
    assert_eq!(fixture.listed(&["--provider", "codex"]), all);

    // Of a range only the entries of its own sessions are read, so it does not count, whichever sessions it has.
    assert_eq!(fixture.listed(&["HEAD~1..HEAD"]), uncounted(all));
    let part = uncounted([is(MAIN, None, 0), is(ONE, Some(MAIN), 0)].concat());
    assert_eq!(fixture.listed(&["HEAD~1"]), part);
    let expected = "\
codex:main  codex m-1  2026-09-28 12:57 UTC  2 steps  1 commit in range  here                         Do it
codex:one   codex m-1  2026-09-28 12:56 UTC  2 steps  1 commit in range  here  started by codex:main  The first half
";
    let out = fixture.ok(&["sessions", "HEAD~1"]);
    assert!(out == expected, "\n{out}\n{expected}");
}

// REQ-CAPTURE-010, REQ-QUERY-001, REQ-QUERY-006
#[test]
fn a_commit_shows_who_started_whom() {
    let fixture = fixture();
    let out = fixture.ok(&["show", "HEAD"]);
    let heads: Vec<&str> = out.lines().filter(|line| line.contains("codex:")).collect();
    // It reads the sessions of the commits only, so it does not count those that one started.
    let expected = [
        "  codex:main  codex m-1  2026-09-28 12:57 UTC  2 steps in 4 min",
        "  codex:one  codex m-1  2026-09-28 12:56 UTC  2 steps in 3 min  started by codex:main",
        "  codex:three  codex m-1  2026-09-28 12:54 UTC  2 steps in 1 min  started by codex:one",
        "  codex:two  codex m-1  2026-09-28 12:55 UTC  2 steps in 2 min  started by codex:main",
    ];
    assert_eq!(heads, expected);
    let (main, one) = (is(MAIN, None, 0), is(ONE, Some(MAIN), 0));
    let (two, three) = (is(TWO, Some(MAIN), 0), is(THREE, Some(ONE), 0));
    let all = uncounted([main.clone(), one.clone(), three, two].concat());
    assert_eq!(fixture.shown(&["HEAD"]), all);
    assert_eq!(fixture.shown(&["HEAD~1"]), uncounted([main, one].concat()));

    // Somebody who withdraws a session from a commit does not say that nobody started it.
    fixture.ok(&["unlink", "HEAD", TWO]);
    assert_eq!(fixture.shown(&["--all", "HEAD"]), all);
}

// REQ-CAPTURE-010, REQ-QUERY-005, FORMATS section 8: every form for people says both. The JSON form is the AgentSession view,
// which has neither.
#[test]
fn the_head_of_a_transcript_shows_both() {
    let fixture = fixture();
    // A session that stands alone has neither line.
    fixture.record("codex:alone", "Alone", 1);
    let parents = [
        (MAIN, None, Some("started 2 sessions")),
        (ONE, Some(MAIN), Some("started 1 session")),
        (TWO, Some(MAIN), None),
        (THREE, Some(ONE), None),
        ("codex:alone", None, None),
    ];
    for (session, parent, started) in parents {
        for (form, end, before, by, count) in [
            (
                "text",
                "\n\n1. Prompt",
                "",
                "\n  Started by      {}",
                "\n  Sub-sessions    {}",
            ),
            (
                "markdown",
                "\n\n## 1. Prompt",
                "`",
                "\n- Started by: `{}`",
                "\n- Sub-sessions: {}",
            ),
            (
                "html",
                "\n</dl>",
                "</code></dd></div>",
                "\n<div><dt>Started by</dt><dd><code dir=\"auto\">{}</code></dd></div>",
                "\n<div><dt>Sub-sessions</dt><dd>{}</dd></div>",
            ),
        ] {
            let page = fixture.ok(&["transcript", session, "--format", form]);
            let (head, _) = page.split_once(end).unwrap();
            // Both stand below the ID of the session, which is the last of the facts.
            let (_, tail) = head.split_once(key(session).id().as_str()).unwrap();
            let by = parent.map(|key| by.replace("{}", key));
            let count = started.map(|words| count.replace("{}", words));
            let expected = [Some(before.to_string()), by, count];
            assert_eq!(tail, String::from_iter(expected.into_iter().flatten()));
        }
        let json = fixture.ok(&["transcript", session, "--json"]);
        assert!(!json.contains("Sub-sessions") && !json.contains("\"started\""));
    }
}

// REQ-CAPTURE-010, REQ-NFR-005: a register that is too large to be read whole still says who started a session. How many it
// started is not known, and not said to be none.
#[test]
fn a_register_over_the_limits_does_not_count_them() {
    let fixture = fixture();
    fixture.overfill();
    let listed = fixture.listed(&[]);
    let parents = |said: &Said| -> Vec<_> {
        said.iter()
            .map(|(key, parent, _)| (key.clone(), parent.clone()))
            .collect()
    };
    let expected = [
        is(MAIN, None, 0),
        is(ONE, Some(MAIN), 0),
        is(TWO, Some(MAIN), 0),
        is(THREE, Some(ONE), 0),
    ];
    assert_eq!(parents(&listed), parents(&expected.concat()));
    assert!(listed.iter().all(|(_, _, started)| started.is_none()));
    let out = fixture.ok(&["sessions"]);
    assert!(out.contains("started by codex:main  "), "{out}");
    assert!(
        out.contains("How many sessions one started is not counted either."),
        "{out}"
    );
    let words = "not counted, because the register is too large";
    for (form, line) in [
        ("text", format!("\n  Sub-sessions    {words}\n")),
        ("markdown", format!("\n- Sub-sessions: {words}\n")),
        ("html", format!("<dt>Sub-sessions</dt><dd>{words}</dd>")),
    ] {
        let page = fixture.ok(&["transcript", MAIN, "--format", form]);
        assert!(page.contains(&line), "{page}");
    }
    // A range has the same shape whatever the size of the register is.
    let main = uncounted(is(MAIN, None, 0));
    assert_eq!(fixture.listed(&["HEAD"])[0], main[0]);
}

// REQ-CAPTURE-010, REQ-NFR-007: a sub-session of which there is only an entry of a newer format is not counted, so the head says
// that there may be more, as `sessions` does. The JSON form has no count.
#[test]
fn a_count_that_a_newer_record_could_change_says_so() {
    let fixture = fixture();
    fixture.record("codex:alone", "Alone", 1);
    let heads = [(MAIN, true), ("codex:alone", false)];
    let check = |of_count: &str| {
        for (session, has_line) in heads {
            for form in ["text", "markdown", "html"] {
                let ran = fixture.run(&["transcript", session, "--format", form]);
                assert_eq!((ran.status, ran.err.as_str()), (0, of_count), "{form}");
                assert_eq!(ran.out.contains("started 2 sessions"), has_line);
                assert_eq!(ran.out.contains("Sub-sessions"), has_line);
            }
            let ran = fixture.run(&["transcript", session, "--json"]);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        }
    };
    check("");
    let newer = "codex:newer";
    let entry = format!("{{\"session\":\"{newer}\",\"t\":\"session\",\"v\":2}}");
    fixture.plant(&[(&format!("sessions/{}", key(newer).id().as_str()), &entry)]);
    let out = fixture.ok(&["sessions"]);
    let last = out.lines().last().unwrap();
    assert!(last.contains("this may be incomplete"), "{out}");
    check(&format!("gitregister: {last}\n"));
}

// REQ-CAPTURE-010, FORMATS section 8: "the entries of the current snapshot count", and the manifest tells for certain.
#[test]
fn the_parent_is_that_of_the_current_snapshot() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(&started_by("codex:p", ONE, "A prompt", 1));
    assert_eq!(fixture.listed(&[]), is(ONE, Some("codex:p"), 0));
    // Another file of the session, which is longer, says another one.
    fixture.imported(&started_by("codex:q", ONE, "Another prompt", 2));
    fixture.ok(&["link", "HEAD", ONE]);
    fixture.ok(&["link", "HEAD", "codex:p"]);
    fixture.ok(&["link", "HEAD", "codex:q"]);
    let expected = [
        is(ONE, Some("codex:q"), 0),
        is("codex:p", None, 0),
        is("codex:q", None, 1),
    ]
    .concat();
    let is_right = || {
        assert_eq!(fixture.listed(&[]), expected);
        assert_eq!(fixture.shown(&["HEAD"]), uncounted(expected.clone()));
    };
    is_right();

    // A false entry of that snapshot, which only the manifest can tell from the true one.
    let state = fixture.ledger().session(&key(ONE)).unwrap();
    let shown = state.shown().unwrap().clone();
    let about = state.entries(&shown)[0].body().clone();
    let lie = SessionBody::new(SessionParts {
        session: key(ONE),
        parent: None,
        provider: about.provider().clone(),
        started: about.started(),
        ended: about.ended(),
        stats: about.stats().clone(),
        transcript: about.transcript().clone(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let record = |entry| Record::new(Body::Session(entry)).unwrap();
    let truth = record(state.entries(&shown)[0].clone());
    let lie = record(SessionEntry::new(shown, lie.unwrap()).unwrap());
    let is_lie_first = lie.id() < truth.id();
    fixture.add(vec![lie]);
    // One in conflict comes after the others, so it is shown when it is the only one that is left.
    let other = state
        .current()
        .iter()
        .find(|id| *id != state.shown().unwrap());
    fixture.add(vec![crate::recorded::tombstone(ONE, other)]);
    let of_one = || fixture.shown(&["HEAD"]).swap_remove(0);
    let by = |parent| uncounted(is(ONE, parent, 0)).remove(0);
    assert_eq!(of_one(), by(Some("codex:q")));
    // Without it the smaller record ID settles it, for the parent and for the count.
    fixture.forget(ONE);
    let (parent, count) = match is_lie_first {
        true => (None, 0),
        false => (Some("codex:q"), 1),
    };
    assert_eq!(of_one(), by(parent));
    let listed = fixture.listed(&[]);
    for expected in [is(ONE, parent, 0), is("codex:q", None, count)] {
        assert!(listed.contains(&expected[0]), "{listed:?}");
    }
}

// REQ-CAPTURE-010, REQ-PRIV-002: a purge hides what a session was, and its entry still says whose it was.
#[test]
fn a_purged_session_keeps_its_parent() {
    let fixture = fixture();
    fixture.add(vec![crate::recorded::tombstone(TWO, None)]);
    let of_two = |said: Said| said.into_iter().find(|one| one.0 == TWO);
    let expected = is(TWO, Some(MAIN), 0);
    assert_eq!(of_two(fixture.listed(&[])).as_ref(), expected.first());
    let expected = uncounted(expected);
    assert_eq!(of_two(fixture.shown(&["HEAD"])).as_ref(), expected.first());
    assert_eq!(fixture.listed(&[])[0], is(MAIN, None, 2)[0]);
    let out = fixture.ok(&["show", "HEAD"]);
    assert!(
        out.contains("  codex:two  started by codex:main\n"),
        "{out}"
    );
}
