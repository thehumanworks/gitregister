//! The endpoints for programs (REQ-SERVE-002).

use super::*;
use crate::import::EXAMPLE;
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

// REQ-SERVE-002: the document of a session is that of `transcript --json`, to the byte, with a transcript and without.
#[test]
fn the_document_of_a_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    for session in ["codex:gone", "codex:purged"] {
        fixture.record(session, "A prompt", 1);
    }
    fixture.forget("codex:gone");
    fixture.add(vec![
        linked(&fixture.id("HEAD"), "codex:never", &["files:1"], None),
        tombstone("codex:purged", None),
    ]);
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    for session in [KEY, "codex:gone", "codex:purged", "codex:never"] {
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
