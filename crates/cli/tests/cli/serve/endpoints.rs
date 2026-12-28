//! The endpoints for programs (REQ-SERVE-002).

use register_kernel::names::SESSION_FORMAT;

use super::*;
use crate::import::EXAMPLE;
use crate::plant::file;
use crate::recorded::{key, linked, tombstone};
use crate::write;

const KEY: &str = "my-agent:run_42";

// REQ-SERVE-002: one element for each commit with a link that counts, in the order asked.
#[test]
fn the_sessions_of_several_commits() {
    let fixture = Fixture::with_store("sha1");
    let ids = ["a", "b", "c", "d"].map(|digit| digit.repeat(40));
    fixture.add(vec![
        linked(&ids[0], "codex:one", &["files:1"], None),
        linked(&ids[1], "codex:two", &["files:1"], None),
        linked(&ids[1], "codex:one", &["files:1"], None),
        linked(&ids[3], "codex:one", &["files:1"], None),
    ]);
    fixture.commits("x", 1);
    fixture.ok(&["unlink", &ids[3], "codex:one"]);
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let [one, two, none, withdrawn] = &ids;
    let asked = format!(
        "{{\"shas\": [\"{two}\", \"{none}\", \"{one}\", \"{withdrawn}\", \"{two}\"], \"later\": true}}"
    );
    let answer = site.look_up(&asked).of(200, JSON);
    assert_eq!(
        answer,
        format!(
            "{{\"commits\":[{{\"sha\":\"{two}\",\"sessions\":[{{\"client_ref\":\"codex:one\"}},{{\"client_ref\":\"codex:two\"}}]}},{{\"sha\":\"{one}\",\"sessions\":[{{\"client_ref\":\"codex:one\"}}]}}]}}\n"
        )
    );
    assert_eq!(
        site.look_up("{\"shas\":[]}").of(200, JSON),
        "{\"commits\":[]}\n"
    );

    let session = |name: &str| key(name).id().as_str().to_string();
    assert_eq!(
        site.get(&format!("/commits/{two}")).of(200, JSON),
        format!(
            "{{\"sessionIds\":[\"{}\",\"{}\"]}}\n",
            session("codex:one"),
            session("codex:two")
        )
    );
    for without in [none, withdrawn] {
        let answer = site.get(&format!("/commits/{without}"));
        assert_eq!(answer.of(200, JSON), "{\"sessionIds\":[]}\n");
    }
}

// REQ-SERVE-002, REQ-SERVE-003: 500 commits and no more, and nothing but the document.
#[test]
fn a_lookup_that_is_none() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let of = |count: usize| {
        let ids = (0..count).map(|number| format!("\"{number:040x}\""));
        format!("{{\"shas\":[{}]}}", ids.collect::<Vec<_>>().join(","))
    };
    assert_eq!(site.look_up(&of(500)).of(200, JSON), "{\"commits\":[]}\n");
    let answer = site.look_up(&of(501)).of(400, JSON);
    assert_eq!(
        answer,
        "{\"error\":\"At most 500 commits are looked up at once.\"}\n"
    );
    let id = "a".repeat(40);
    for wrong in [
        "",
        "[]",
        "{}",
        "secret",
        "{\"shas\":\"secret\"}",
        "{\"shas\":[1]}",
        "{\"shas\":[\"abc123\"]}",
        "{\"shas\":[\"HEAD\"]}",
        &format!("{{\"shas\":[\"{id}\"],\"shas\":[]}}"),
        &format!("{{\"shas\":[\"{id}\"]}}x"),
    ] {
        let answer = site.look_up(wrong).of(400, JSON);
        assert_eq!(
            answer,
            "{\"error\":\"The body has to be a JSON object with the member 'shas', a list of whole commit IDs.\"}\n",
            "{wrong}"
        );
    }
}

// REQ-SERVE-002: the document of a session is that of `transcript --json`, to the byte.
#[test]
fn the_document_of_a_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    fixture.record("codex:one", "A prompt", 1);
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    for session in [KEY, "codex:one"] {
        let printed = fixture.run(&["transcript", session, "--json"]).out;
        assert!(printed.len() > 100);
        assert_eq!(
            site.get(&format!("/agent_sessions/{session}"))
                .of(200, JSON),
            printed
        );
        let id = key(session).id().as_str().to_string();
        assert_eq!(
            site.get(&format!("/agent_sessions/{id}")).of(200, JSON),
            printed
        );
    }
    for name in ["codex:nobody", &"a".repeat(64)] {
        let answer = site.get(&format!("/agent_sessions/{name}")).json(404);
        let sentence = answer.get("error").and_then(Json::as_str).unwrap();
        assert!(
            sentence.starts_with("The register has no session"),
            "{sentence}"
        );
    }
}

/// What the document of a session without a transcript says. What only its entry in the ledger tells is `null` without one.
fn summary(session: &str, commit: Option<&str>, has_entry: bool, redacted: &str) -> String {
    let link = |id| format!("{{\"type\":\"commit\",\"ref\":\"{id}\",\"title\":null,\"url\":null}}");
    let known = |value: &str| if has_entry { value } else { "null" }.to_string();
    let (id, native) = (key(session).id().as_str().to_string(), &session[6..]);
    let links = commit.map(link).unwrap_or_default();
    let model = known("\"m-1\"");
    let (started, ended) = (
        known("\"2026-09-28T12:53:20Z\""),
        known("\"2026-09-28T12:54:20Z\""),
    );
    let steps = known("2");
    format!(
        "{{\"contractVersion\":1,\"id\":\"{id}\",\"title\":null,\"status\":\"finished\",\"statusLabel\":\"Finished\",\
        \"provider\":{{\"kind\":\"codex\",\"label\":\"codex\",\"agent\":null,\"model\":{model},\"client\":null,\"version\":null}},\
        \"actor\":null,\"startedAt\":{started},\"endedAt\":{ended},\"summary\":null,\"links\":[{links}],\
        \"metrics\":{{\"steps\":{steps},\"tokens\":null,\"costUsd\":null,\"activeDurationMs\":null}},\"transcript\":[],\
        \"access\":{{\"level\":\"summary\",\"reason\":\"not-local\",\"transcriptAvailable\":false,\"redacted\":[{redacted}]}},\
        \"origin\":{{\"adapter\":\"gitregister\",\"nativeId\":\"{native}\",\"url\":null}}}}\n"
    )
}

// REQ-SERVE-002: every session that the register knows has a document of the contract. Without a transcript to print it is the
// summary (FORMATS section 5.2), with what the ledger knows, whatever the reason is.
#[test]
fn a_session_without_a_transcript_has_a_summary() {
    let fixture = Fixture::with_store("sha1");
    let head = fixture.id("HEAD");
    for session in ["gone", "damaged", "newer", "scrubbed", "purged"] {
        fixture.record(&format!("codex:{session}"), "A secret prompt", 1);
    }
    let scrubbed = fixture.snapshots("codex:scrubbed");
    fixture.add(vec![
        linked(&head, "codex:gone", &["files:1"], None),
        linked(&head, "codex:never", &["files:1"], None),
        tombstone("codex:scrubbed", Some(&scrubbed[0])),
        tombstone("codex:purged", None),
    ]);
    fixture.forget("codex:gone");
    fixture.replace_content("codex:damaged", &[file("format", SESSION_FORMAT)]);
    fixture.replace_content("codex:newer", &[file("format", "gitregister-session 2\n")]);
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let not_here = "\"transcript\"";
    for (session, commit, has_entry) in [
        ("codex:gone", Some(head.as_str()), true),
        ("codex:damaged", None, true),
        ("codex:newer", None, true),
        ("codex:scrubbed", None, false),
        ("codex:purged", None, false),
        ("codex:never", Some(&head), false),
    ] {
        let expected = summary(session, commit, has_entry, not_here);
        for name in [session, key(session).id().as_str()] {
            let answer = site.get(&format!("/agent_sessions/{name}"));
            assert_eq!(answer.of(200, JSON), expected);
        }
        // The command goes on saying which case it is.
        let printed = fixture.run(&["transcript", session, "--json"]);
        assert_eq!(printed.status, 2);
        assert!(printed.json().get("error").is_some());
    }
    // A link that only a newer version can read could be one of this session.
    let newer = format!("{{\"commit\":\"{head}\",\"t\":\"link\",\"v\":2}}");
    fixture.plant(&[(&format!("links/{head}"), &newer)]);
    let expected = summary("codex:damaged", None, true, "\"transcript\",\"links\"");
    let answer = site.get("/agent_sessions/codex:damaged");
    assert_eq!(answer.of(200, JSON), expected);
}

// REQ-SERVE-001, REQ-SERVE-002: the ID in an address is that of one session. What other agents call theirs changes nothing,
// not even when it is the same digits: every link of the pages would end at a refusal.
#[test]
fn an_id_is_not_taken_for_the_own_id_of_another_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let head = fixture.id("HEAD");
    let id = |session: &str| key(session).id().as_str().to_string();
    let unknown = "ab".repeat(32);
    let alike = [KEY, "codex:linked"].map(|session| format!("codex:{}", id(session)));
    let longer = format!("codex:{}-x", id(KEY));
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let mut of = |session: &str| {
        let paths = ["/view/session/", "/agent_sessions/"];
        paths.map(|path| site.get(&format!("{path}{session}")))
    };
    fixture.add(vec![linked(&head, "codex:linked", &["files:1"], None)]);
    let sessions = [KEY, "codex:linked"];
    let before = sessions.map(|session| of(&id(session)));
    let others = [&alike[0], &alike[1], &longer, &format!("codex:{unknown}")];
    let others = others.map(|session| linked(&head, session, &["files:1"], None));
    fixture.add(others.to_vec());
    for (session, [page, document]) in sessions.iter().zip(before) {
        let [page_now, document_now] = of(&id(session));
        assert_eq!(page_now.page(), page.page());
        assert_eq!(document_now.of(200, JSON), document.of(200, JSON));
    }
    // Nor is one found that only has these digits as its own ID.
    let [page, document] = of(&unknown);
    assert!(page.of(404, TEXT).contains("no session with this ID"));
    document.json(404);
}

// REQ-SERVE-002: the server lives while the register is damaged, and is not ready.
#[test]
fn the_two_probes() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    // A register with nothing in it is one.
    assert_eq!(site.get("/-/readiness").of(200, TEXT), "ok\n");
    fixture.record("codex:one", "A prompt", 1);
    assert_eq!(site.get("/-/readiness").of(200, TEXT), "ok\n");
    fixture.plant(&[("links/no-commit", "{}")]);
    assert_eq!(site.get("/-/liveness").of(200, TEXT), "ok\n");
    let sentence = site.get("/-/readiness").of(503, TEXT);
    // Whoever asks this has not shown the key, and gets no path and no name of a record.
    let expected = "The register cannot be read. Run 'gitregister doctor' to see why.\n";
    assert_eq!(sentence, expected);
    let sentence = site.get("/view/session/codex:one").of(503, TEXT);
    assert!(sentence.contains("not a valid ledger"), "{sentence}");
    let answer = site.get("/agent_sessions/codex:one").json(503);
    assert!(answer.get("error").is_some());
    write(&format!("{}/HEAD", fixture.store()), b"nonsense");
    assert_eq!(site.get("/-/readiness").of(503, TEXT), expected);
}
