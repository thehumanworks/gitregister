//! Sessions that the store has and that `register.exclude` covers since: no commit is linked to them any more, whatever became of
//! their transcripts (ARCHITECTURE section 5.3).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use register_core::event::Phase;
use register_core::ids::SessionKey;
use register_kernel::names::{LEDGER_REF, session_ref};

use super::commits::{BEGIN, link, made};
use super::waiting::at;
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::antigravity::{ID, conversation};
use crate::scan::rollout;
use crate::{Fixture, git, write};

/// What became of the transcript since its capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Same,
    Gone,
    /// It has only its beginning, without the file that is excluded.
    Cut,
    /// It lies in a folder that is now a link to one of elsewhere.
    Outside,
    /// Nobody can look into the folder that it lies in.
    Barred,
    /// Over the limit, so that nobody reads it.
    TooLarge,
    /// It has grown, and capture is paused.
    Paused,
    /// It is gone, and so is what the hooks told of the session: only a marker names it.
    Forgotten,
}

const ALL: [Now; 8] = [
    Now::Same,
    Now::Gone,
    Now::Cut,
    Now::Outside,
    Now::Barred,
    Now::TooLarge,
    Now::Paused,
    Now::Forgotten,
];

/// Does that to the transcript of a session.
fn becomes(fixture: &Fixture, now: Now, session: &SessionKey, transcript: &str) {
    let register = fixture.register();
    let grown = fs::read_to_string(transcript).unwrap() + "\n";
    match now {
        Now::Same => {}
        Now::Gone => fs::remove_file(transcript).unwrap(),
        Now::Cut => {
            let lines = grown.split_inclusive('\n');
            let begin: String = lines
                .take_while(|line| !line.contains("beds.txt"))
                .collect();
            assert!(!begin.is_empty());
            write(transcript, begin.as_bytes());
        }
        Now::Outside => {
            let (folder, elsewhere) = (fixture.dir.at("home/.codex"), fixture.dir.at("elsewhere"));
            assert!(transcript.starts_with(&folder));
            fs::rename(&folder, &elsewhere).unwrap();
            symlink(&elsewhere, &folder).unwrap();
        }
        Now::Barred => {
            let (folder, _) = transcript.rsplit_once('/').unwrap();
            fs::set_permissions(folder, fs::Permissions::from_mode(0o000)).unwrap();
        }
        Now::TooLarge => {
            write(transcript, grown.as_bytes());
            fixture.configure("register.maxTranscriptBytes", "1000");
        }
        Now::Paused => {
            write(transcript, grown.as_bytes());
            write(&format!("{register}/state/paused"), b"");
        }
        Now::Forgotten => {
            fs::remove_file(transcript).unwrap();
            let id = session.id();
            fs::remove_file(format!("{register}/state/sessions/{}", id.as_str())).unwrap();
        }
    }
}

const MARKERS: [(&str, Option<&str>); 1] = [("antigravity", Some(ID))];

pub fn place_of(fixture: &Fixture) -> String {
    let logs = format!("home/.gemini/antigravity/brain/{ID}/.system_generated/logs");
    fixture.dir.at(&format!("{logs}/transcript.jsonl"))
}

/// A conversation of Antigravity that is recorded. It changed this file, and spoke in the repository and in this directory of it.
pub fn talked(fixture: &Fixture, file: &str, below: &str) -> SessionKey {
    let text = conversation(file, "Done.").replace("2026-12-01", "2026-11-03");
    said(fixture, &text, below)
}

/// The same with this transcript.
pub fn said(fixture: &Fixture, text: &str, below: &str) -> SessionKey {
    let session = SessionKey::new(&format!("antigravity:{ID}")).unwrap();
    let transcript = place_of(fixture);
    write(&transcript, text.as_bytes());
    for (number, below) in [(1, ""), (2, below)] {
        let cwd = format!("{}{below}", fixture.code);
        fs::create_dir_all(&cwd).unwrap();
        let spoke = spoke(&cwd, BEGIN + 9000, Phase::End, &session, &transcript);
        fixture.queue(number, spoke);
    }
    fixture.drain_with(&mut at(fixture, 9100));
    assert_eq!(fixture.stored(&session).len(), 1);
    session
}

// REQ-PRIV-004, REQ-LINK-008: the session was recorded and linked before somebody excluded a file of it. It gets no link from then on,
// neither by what it did nor by the marker of a hook, and the link that it has stays. Without the exclusion it gets one, but while a
// pause holds back what its transcript says.
#[test]
fn a_recorded_session_that_is_excluded_since_gets_no_new_link() {
    for now in ALL {
        for (has_marker, is_excluded) in
            [(true, false), (true, true), (false, false), (false, true)]
        {
            let is_known = has_marker || now != Now::Forgotten;
            let fixture = Fixture::with_store("sha1");
            let session = codex(CODEX_ID);
            let own = fixture.commit(11, &["x"]);
            let transcript = fixture.place_codex(fixture.told(CODEX, &own));
            let spoke = spoke(
                &fixture.code,
                BEGIN + 800,
                Phase::End,
                &session,
                &transcript,
            );
            fixture.queue(1, spoke);
            fixture.queue_commit(2, 11, &own);
            fixture.drain_with(&mut at(&fixture, 900));
            let first = link(session.clone(), "agent", &["tool-commit"]);
            assert_eq!(fixture.links_at(&own, 900), std::slice::from_ref(&first));

            if is_excluded {
                fixture.configure("register.exclude", "beds.txt");
            }
            becomes(&fixture, now, &session, &transcript);
            let later = fixture.commit(1000, &["beds.txt"]);
            let markers = [("codex", Some(CODEX_ID))];
            let markers = if has_marker { &markers[..] } else { &[] };
            fixture.queue(3, made(&fixture.code, 1000, &later, markers));
            fixture.drain_with(&mut at(&fixture, 1100));

            let case = format!("{now:?} {has_marker} {is_excluded}");
            assert_eq!(fixture.links_at(&own, 1100), [first], "{case}");
            let is_held = now == Now::Paused && !is_excluded;
            let expected = match (is_excluded || is_held || !is_known, has_marker) {
                (true, _) => vec![],
                (false, true) => vec![link(session, "agent", &["env:codex", "files:1"])],
                (false, false) => vec![link(session, "assisted", &["files:1"])],
            };
            assert_eq!(fixture.links_at(&later, 1100), expected, "{case}");
            let left = if is_held { vec![name(3)] } else { vec![] };
            assert_eq!(
                (fixture.queued(), fixture.log()),
                (left, String::new()),
                "{case}"
            );
            if now == Now::Barred {
                // So that the directory of the test can be deleted.
                let (folder, _) = transcript.rsplit_once('/').unwrap();
                fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
    }
}

// REQ-PRIV-004, REQ-LINK-008: a marker that names a session which is excluded since does not count for another one, and the other one
// has the link that its own work gives.
#[test]
fn the_marker_of_a_session_that_is_excluded_since_counts_for_nobody() {
    for now in [Now::Same, Now::Gone, Now::Forgotten] {
        let fixture = Fixture::with_store("sha1");
        let (named, other) = (codex(CODEX_ID), claude(CLAUDE_ID));
        let own = fixture.commit(11, &["x"]);
        let transcript = fixture.place_codex(fixture.told(CODEX, &own));
        fixture.stop(1, &named, &transcript);
        fixture.drain();
        fixture.configure("register.exclude", "beds.txt");
        becomes(&fixture, now, &named, &transcript);
        let commit = fixture.commit(60, &["plan.txt"]);
        let of_other = fixture.place_claude(fixture.told(CLAUDE, &commit));
        fixture.stop(2, &other, &of_other);
        let markers = [("codex", Some(CODEX_ID))];
        fixture.queue(3, made(&fixture.code, 60, &commit, &markers));
        fixture.drain();
        let expected = link(other, "assisted", &["files:1"]);
        assert_eq!(fixture.links(&commit), [expected], "{now:?}");
    }
}

// REQ-PRIV-004 (FORMATS section 5.5): an edit that failed, and one whose name is not absolute, are not among what is kept of a
// session for links. The transcript that is stored has them, and the state of the session has the directories.
#[test]
fn what_the_facts_leave_out_is_asked_of_the_stored_transcript() {
    for (below, file, is_done, is_excluded) in [
        ("", "private/x", true, true),
        ("", "private/x", false, true),
        ("/private", "x", true, true),
        ("", "x", true, false),
    ] {
        for now in [Now::Same, Now::Gone] {
            let fixture = Fixture::with_store("sha1");
            let text = conversation(file, "Done.").replace("2026-12-01", "2026-11-03");
            let text = match is_done {
                true => text,
                false => text.replace("\"Edited.\"", "\"no\",\"error\":\"denied\""),
            };
            let session = said(&fixture, &text, below);

            fixture.configure("register.exclude", "private");
            becomes(&fixture, now, &session, &place_of(&fixture));
            let commit = fixture.commit(9200, &["y"]);
            fixture.queue(3, made(&fixture.code, 9200, &commit, &MARKERS));
            fixture.drain_with(&mut at(&fixture, 9300));
            let expected = match is_excluded {
                true => vec![],
                false => vec![link(session, "agent", &["env:antigravity"])],
            };
            let found = fixture.links_at(&commit, 9300);
            assert_eq!(found, expected, "{below} {file} {is_done} {now:?}");
        }
    }
}

// REQ-PRIV-004: an agent wrote a file by a name that is not absolute. No link comes of such a name, and it is excluded all the same.
#[test]
fn a_name_that_is_not_absolute_is_excluded_since() {
    for is_excluded in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let text = fixture.told(CLAUDE, &fixture.commit(11, &["x"]));
        let file = format!("{}/beds/north.txt", fixture.code);
        assert!(text.contains(&file));
        let transcript = fixture.place_claude(text.replace(&file, "beds/north.txt"));
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        if is_excluded {
            fixture.configure("register.exclude", "beds/");
        }
        let commit = fixture.commit(60, &["plan.txt"]);
        fixture.queue_commit(2, 60, &commit);
        fixture.drain();
        assert_eq!(fixture.links(&commit).is_empty(), is_excluded);
    }
}

// REQ-CAPTURE-008, REQ-PRIV-004: the file of the first capture is one of two that the thread has now, and they cannot be read as one.
// Where a transcript lies says nothing of what the session wrote.
#[test]
fn a_thread_that_cannot_be_read_any_more_is_judged_by_the_store() {
    for is_excluded in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let session = codex(CODEX_ID);
        let own = fixture.commit(11, &["x"]);
        let transcript = fixture.place_codex(fixture.told(CODEX, &own));
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        fixture.place(&rollout(&format!("{CODEX_ID}_x")), CLAUDE);
        if is_excluded {
            fixture.configure("register.exclude", "beds.txt");
        }
        let later = fixture.commit(200, &["beds.txt"]);
        fixture.queue_commit(2, 200, &later);
        fixture.drain();
        assert_eq!(fixture.links(&later).is_empty(), is_excluded);
        assert_eq!((fixture.queued(), fixture.log()), (vec![], String::new()));
        let kept = git(fixture.store(), &["for-each-ref", "refs/register/sessions"]);
        assert!(!kept.is_empty());
    }
}

// REQ-PRIV-004. After a change of exclusions even complete link facts are no answer about attempted writes.
#[test]
fn an_unfinished_write_in_a_stored_snapshot_withholds_a_later_link() {
    use register_core::drain::{Parsed, SessionFacts};

    let pending = r#"{"type":"assistant","cwd":"/work/garden","message":{"content":[{"type":"tool_use","id":"last","name":"Write","input":{"file_path":"private.txt"}}]}}"#;
    let failed = r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","id":"last","changes":{"private.txt":{"type":"add"}},"status":"failed"}}}"#;
    for (session, original, call) in [
        (claude(CLAUDE_ID), CLAUDE, pending),
        (codex(CODEX_ID), CODEX, failed),
    ] {
        for (exclude, saved) in [
            ("other.txt", "here"),
            ("private.txt", "here"),
            ("private.txt", "gone"),
            ("private.txt", "damaged"),
            ("other.txt", "gone"),
            ("", "gone"),
        ] {
            let fixture = Fixture::with_store("sha1");
            let own = fixture.commit(11, &["x"]);
            let text = fixture.told(&format!("{original}\n{call}\n"), &own);
            let transcript = match session.provider() {
                "codex" => fixture.place_codex(text),
                _ => fixture.place_claude(text),
            };
            fixture.stop(1, &session, &transcript);
            fixture.drain();
            let path = format!(
                "{}/state/facts/{}",
                fixture.register(),
                session.id().as_str()
            );
            let Parsed::Known(facts) = SessionFacts::parse(&fs::read(path).unwrap()).unwrap()
            else {
                panic!("expected current facts");
            };
            assert!(!facts.is_partial());
            assert!(!facts.edited().any(|name| name.ends_with("private.txt")));
            fs::remove_file(transcript).unwrap();
            // Only the transcript shows the attempt. Neither the ledger nor the facts change.
            let name = session_ref(session.id().as_str()).unwrap();
            match saved {
                "gone" => {
                    git(fixture.store(), &["update-ref", "-d", &name]);
                }
                "damaged" => {
                    git(fixture.store(), &["update-ref", &name, LEDGER_REF]);
                }
                _ => {}
            }
            if !exclude.is_empty() {
                fixture.configure("register.exclude", exclude);
            }
            let later = fixture.commit(200, &["readme"]);
            let marker = [(session.provider(), Some(session.native()))];
            fixture.queue(2, made(&fixture.code, 200, &later, &marker));
            fixture.drain();
            assert_eq!(
                fixture.links(&later).is_empty(),
                exclude == "private.txt" || (saved != "here" && !exclude.is_empty()),
                "{session:?} {exclude} {saved}"
            );
        }
    }
}

// REQ-PRIV-004, REQ-CAPTURE-009: the missing snapshot prevents a marker link, but the Stop
// event still has work to do. On the next drain it can capture and link the recovered file.
#[test]
fn an_inconclusive_exclusion_does_not_retire_a_stop() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let text = fixture.told(CLAUDE, &fixture.commit(11, &["x"]));
    let transcript = fixture.place_claude(&text);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    let reference = session_ref(session.id().as_str()).unwrap();
    git(fixture.store(), &["update-ref", "-d", &reference]);
    fs::remove_file(&transcript).unwrap();
    fixture.configure("register.exclude", "other.txt");
    fixture.stop(2, &session, &transcript);
    let later = fixture.commit(200, &["readme"]);
    let marker = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(3, made(&fixture.code, 200, &later, &marker));
    fixture.drain_with(&mut at(&fixture, 210));
    assert_eq!(fixture.queued(), [name(2), name(3)]);
    assert!(fixture.tried().contains(&name(2)));
    assert!(fixture.ledger().pair(&later, &session).links().is_empty());

    let text = text + &fixture.told(&super::another_prompt("Recovered."), &later);
    fixture.place_claude(&text);
    fixture.drain_with(&mut at(&fixture, 220));
    assert!(!fixture.queued().contains(&name(2)));
    assert_eq!(fixture.stored(&session), [text]);
    let expected = link(session, "agent", &["env:claude-code"]);
    assert_eq!(fixture.links_at(&later, 221), [expected]);
}
