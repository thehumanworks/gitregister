//! Sessions that the register has and that `register.exclude` covers since (ARCHITECTURE section 5.3).

use std::fs;

use register_core::event::Phase;

use super::number;
use crate::antigravity::conversation;
use crate::drain::commits::{BEGIN, link, made};
use crate::drain::excluded_since::{place_of, said, talked};
use crate::drain::waiting::at;
use crate::drain::{CODEX, CODEX_ID, codex, name, spoke};
use crate::{Fixture, run_on, write};

// REQ-PRIV-004, REQ-LINK-008: a session was recorded and linked before somebody excluded a file of it. Whatever became of its
// transcript, no scan links a commit to it from then on, and the link that it has stays.
#[test]
fn a_recorded_session_that_is_excluded_since_is_not_linked() {
    for now in ["same", "gone", "paused"] {
        for is_excluded in [false, true] {
            let fixture = Fixture::with_store("sha1");
            fixture.begun_at(0);
            let own = fixture.commit(11, &["x"]);
            let transcript = fixture.place_codex(fixture.told(CODEX, &own));
            fixture.scan(&[]);
            let first = fixture.links(&own);
            assert_eq!(first.len(), 1);

            if is_excluded {
                fixture.configure("register.exclude", "beds.txt");
            }
            match now {
                "gone" => fs::remove_file(&transcript).unwrap(),
                "paused" => {
                    let grown = fs::read_to_string(&transcript).unwrap() + "\n";
                    fixture.place_codex(grown);
                    write(&format!("{}/state/paused", fixture.register()), b"");
                }
                _ => {}
            }
            let later = fixture.commit(200, &["beds.txt"]);
            let case = format!("{now} {is_excluded}");
            let planned = fixture.scanned(&["--dry-run"]);
            let document = fixture.scanned(&[]);
            for document in [&planned, &document] {
                let is_linked = u64::from(!is_excluded);
                assert_eq!(number(document, "links"), is_linked, "{case}");
                assert_eq!(number(document, "commits.looked"), 2, "{case}");
                let is_refused = u64::from(is_excluded && now != "gone");
                let refused = number(document, "files.refused.excluded");
                assert_eq!(refused, is_refused, "{case}");
                let is_unchanged = u64::from(!is_excluded && now == "same");
                let unchanged = number(document, "sessions.unchanged");
                assert_eq!(unchanged, is_unchanged, "{case}");
            }
            assert_eq!(fixture.links(&own), first, "{case}");
            let expected = link(codex(CODEX_ID), "assisted", &["files:1", "scan"]);
            let expected = Vec::from_iter((!is_excluded).then_some(expected));
            assert_eq!(fixture.links(&later), expected, "{case}");
        }
    }
}

// REQ-PRIV-004, REQ-LINK-008 (point 4 of the packet): the event of a commit waits for another session, and its marker names one that is
// excluded since. The scan decides the commit and does not link it to that one.
#[test]
fn a_marker_of_a_session_that_is_excluded_since_gives_no_link() {
    for is_excluded in [false, true] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let own = fixture.commit(11, &["x"]);
        let transcript = fixture.place_codex(fixture.told(CODEX, &own));
        fixture.scan(&[]);
        fs::remove_file(&transcript).unwrap();
        // Another one is open, and nothing says yet what it does.
        let idle = codex(&CODEX_ID.replace("01a1", "01a2"));
        let begun = fixture.place("c/idle.jsonl", "");
        let said = spoke(&fixture.code, BEGIN + 190, Phase::Start, &idle, &begun);
        fixture.queue(1, said);
        if is_excluded {
            fixture.configure("register.exclude", "beds.txt");
        }
        let later = fixture.commit(200, &["y"]);
        let markers = [("codex", Some(CODEX_ID))];
        fixture.queue(2, made(&fixture.code, 200, &later, &markers));
        fixture.drain_with(&mut at(&fixture, 210));
        assert_eq!(fixture.queued(), [name(2)]);
        let mut machine = at(&fixture, 300);
        machine.drains = true;
        let ran = run_on(&["scan"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        let expected = link(codex(CODEX_ID), "agent", &["env:codex"]);
        let expected = Vec::from_iter((!is_excluded).then_some(expected));
        assert_eq!(fixture.links_at(&later, 301), expected);
    }
}

// REQ-PRIV-004: the transcript was written anew since, and has the excluded file no more. What counts is the snapshot that this scan
// takes, and `--dry-run` says the same as the scan that follows it.
#[test]
fn a_session_that_is_captured_anew_is_judged_by_its_new_transcript() {
    for is_excluded in [true, false] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let text = fixture.told(CODEX, &fixture.commit(11, &["x"]));
        fixture.place_codex(&text);
        fixture.scan(&[]);
        if is_excluded {
            fixture.configure("register.exclude", "beds.txt");
        }
        fixture.place_codex(text.replace("beds.txt", "plan-b.txt"));
        let later = fixture.commit(200, &["plan-b.txt"]);
        for more in [&["--dry-run"][..], &[]] {
            let document = fixture.scanned(more);
            assert_eq!(number(&document, "links"), 1, "{more:?} {is_excluded}");
        }
        let expected = link(codex(CODEX_ID), "assisted", &["files:1", "scan"]);
        assert_eq!(fixture.links(&later), [expected]);
    }
}

// REQ-PRIV-004, REQ-NFR-007: whether a session is excluded cannot be known, because a newer version wrote its state. Then no scan links
// a commit to it, until that is known. Without `register.exclude` nobody asks.
#[test]
fn a_session_of_which_the_exclusion_cannot_be_told_is_not_linked() {
    for is_asked in [true, false] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let session = talked(&fixture, &format!("{}/y", fixture.code), "");
        fs::remove_file(place_of(&fixture)).unwrap();
        let id = session.id().as_str();
        let state = format!("{}/state/sessions/{id}", fixture.register());
        let was = fs::read_to_string(&state).unwrap();
        let newer = was.replace("\"v\":1", "\"v\":2");
        assert_ne!(newer, was);
        write(&state, newer.as_bytes());
        if is_asked {
            fixture.configure("register.exclude", "private");
        }
        let commit = fixture.commit(9200, &["y"]);
        let expected = link(session, "assisted", &["files:1", "scan"]);
        fixture.scan(&[]);
        let now = Vec::from_iter((!is_asked).then_some(expected.clone()));
        assert_eq!(fixture.links(&commit), now);
        write(&state, was.as_bytes());
        fixture.scan(&[]);
        assert_eq!(fixture.links(&commit), [expected]);
    }
}

// REQ-PRIV-004: the transcript names an excluded file from a directory that only the state of the session has. The file that it is
// linked for is another one.
#[test]
fn the_directories_of_the_state_count_for_the_exclusion() {
    for (below, is_excluded) in [("", false), ("/private", true)] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        // The last step has another edit.
        let last = r#"Done.","tool_calls":[{"name":"edit_file","args":{"Path":"x"}}],"n":""#;
        let text = conversation(&format!("{}/y", fixture.code), last);
        let text = text.replace("2026-12-01", "2026-11-03");
        let session = said(&fixture, &text, below);
        fs::remove_file(place_of(&fixture)).unwrap();
        fixture.configure("register.exclude", "private");
        let commit = fixture.commit(9200, &["y"]);
        fixture.scan(&[]);
        let expected = link(session, "assisted", &["files:1", "scan"]);
        let expected = Vec::from_iter((!is_excluded).then_some(expected));
        assert_eq!(fixture.links(&commit), expected);
    }
}
