//! Codex threads whose transcript is in several files (FORMATS section 5.4).

use register_core::capture::{Captured, Part};
use register_core::drain::Parsed;
use register_core::ids::SessionKey;

use super::{CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, codex, name};
use crate::Fixture;
use crate::disturbed::Disturbed;

const NEXT_ID: &str = "01a1aa31-5000-7c2b-9d3e-4f5a6b7c8d9e";

/// The name of the first file of a thread, and of the one that goes on with it.
pub fn names(thread: &str) -> [String; 2] {
    [
        format!("rollout-2026-11-03T08-00-00-{thread}.jsonl"),
        format!("rollout-2026-11-05T09-00-00-{thread}_{NEXT_ID}.jsonl"),
    ]
}

/// What a file has that goes on with the thread of `text`.
pub fn next(text: &str) -> String {
    let meta = text.lines().next().unwrap();
    let begun = meta.rfind("\"timestamp\":\"2026-11-03T").unwrap();
    let (before, after) = meta.split_at(begun);
    let after = after.replacen("2026-11-03T", "2026-11-05T", 1);
    let said = "{\"timestamp\":\"2026-11-05T09:00:01.000Z\",\"ordinal\":1,\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_aborted\",\"turn_id\":\"t9\",\"reason\":\"interrupted\"}}\n";
    format!("{before}{after}\n{said}")
}

fn drain(fixture: &Fixture) -> Disturbed {
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    machine
}

// REQ-CAPTURE-001, REQ-CAPTURE-005, REQ-NFR-007: the second file appears after the first capture, in the directory of
// another day or among the archived ones. Whichever of the two an event names, the snapshot has both and goes on with the
// one before.
#[test]
fn a_thread_that_goes_on_in_another_file_is_one_transcript() {
    for (later, is_next_named) in [
        ("home/.codex/sessions/2026/11/05", true),
        ("home/.codex/sessions/2026/11/05", false),
        ("home/.codex/archived_sessions", true),
        ("home/.codex/archived_sessions", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        let session = codex(CODEX_ID);
        let [first, second] = names(CODEX_ID);
        let begun = fixture.place(&format!("c/2026/11/03/{first}"), CODEX);
        fixture.stop(1, &session, &begun);
        drain(&fixture);
        assert_eq!(fixture.stored(&session), [CODEX]);
        let before = fixture.current(&session);

        let gone_on = fixture.place(&format!("{later}/{second}"), next(CODEX));
        let named = if is_next_named { &gone_on } else { &begun };
        fixture.stop(2, &session, named);
        drain(&fixture);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let whole = [CODEX.to_string(), next(CODEX)].concat();
        assert_eq!(fixture.stored(&session), [whole]);
        let after = fixture.current(&session);
        assert!(after.len() == 1 && after != before);
        assert_eq!(fixture.ledger().sessions().len(), 1);

        // Nothing is written when nothing changed.
        let refs = fixture.refs();
        fixture.stop(3, &session, named);
        drain(&fixture);
        assert_eq!((fixture.refs(), fixture.queued().len()), (refs, 0));
    }
}

/// What `captured` says of a session.
fn captured(fixture: &Fixture, session: &SessionKey) -> Captured {
    let id = session.id().as_str();
    let bytes = std::fs::read(format!("{}/state/captured/{id}", fixture.register())).unwrap();
    match Captured::parse(&bytes) {
        Some(Parsed::Known(captured)) => captured,
        other => panic!("{other:?}"),
    }
}

// REQ-CAPTURE-005, REQ-NFR-004, FORMATS section 6: a thread of several files is known by the size and the time of each. No
// file of an unchanged one is read, and Git is asked no more than for one file. A copy of a file, which adds nothing, is
// no news either.
#[test]
fn an_unchanged_thread_is_not_read() {
    let session = codex(CODEX_ID);
    let [first, second] = names(CODEX_ID);
    let place = format!("c/2026/11/03/{first}");
    let mut commands = Vec::new();
    for others in [
        &[][..],
        &["c/2026/11/05/"],
        &["home/.codex/archived_sessions/", "c/2026/11/05/"],
    ] {
        let fixture = Fixture::with_store("sha1");
        let begun = fixture.place(&place, CODEX);
        let next = next(CODEX);
        let others = others.iter();
        let others = others.map(|directory| fixture.place(&format!("{directory}{second}"), &next));
        let others: Vec<String> = others.collect();
        fixture.stop(1, &session, &begun);
        drain(&fixture);
        let state = captured(&fixture, &session);
        assert_eq!(
            (state.path, state.bytes),
            (begun.clone(), CODEX.len() as u64)
        );
        let mut paths: Vec<String> = state.parts.iter().map(|part| part.path.clone()).collect();
        paths.sort();
        let mut expected = others.clone();
        expected.sort();
        assert_eq!(paths, expected);
        let is_known = |part: &Part| part.bytes == next.len() as u64 && part.modified.is_some();
        assert!(state.parts.iter().all(is_known), "{:?}", state.parts);

        fixture.stop(2, &session, &begun);
        let mut machine = drain(&fixture);
        let is_read = |path: &&String| machine.reads_of(path) > 0;
        assert_eq!(others.iter().chain([&begun]).find(is_read), None);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        commands.push(std::mem::take(&mut machine.git).len());

        // Every file counts.
        if let Some(last) = others.last() {
            let whole = [CODEX, &next, &next[next.find('\n').unwrap() + 1..]].concat();
            let grown = &whole[CODEX.len()..];
            for file in &others {
                std::fs::write(file, grown).unwrap();
            }
            fixture.stop(3, &session, &begun);
            let machine = drain(&fixture);
            assert_eq!(machine.reads_of(last), 1);
            assert_eq!(fixture.stored(&session), [whole]);
        }
    }
    assert!(
        commands.iter().all(|count| *count == commands[0]),
        "{commands:?}"
    );
}

// REQ-CAPTURE-005, FORMATS section 6: the files are listed in the order in which they are joined, which is not that of their
// names or their places, and a part that is a link is never taken for known.
#[test]
fn the_files_of_a_thread_stand_as_they_are_joined() {
    let session = codex(CODEX_ID);
    let [first, second] = names(CODEX_ID);
    let fixture = Fixture::with_store("sha1");
    let begun = fixture.place(&format!("c/2026/11/03/{first}"), CODEX);
    // The later one lies in the directory of the earlier day.
    let later = next(CODEX).replacen("2026-11-05T", "2026-11-06T", 1);
    let later = fixture.place(&format!("c/2026/11/04/{second}"), later);
    let between = second.replace(NEXT_ID, &NEXT_ID.replace("50", "60"));
    let real = fixture.place(&format!("c/real/{between}"), next(CODEX));
    let between = fixture.of_agent(&format!("c/2026/11/05/{between}"));
    std::fs::create_dir_all(between.rsplit_once('/').unwrap().0).unwrap();
    std::os::unix::fs::symlink(real, &between).unwrap();
    fixture.stop(1, &session, &begun);
    drain(&fixture);
    let parts = captured(&fixture, &session).parts;
    let parts: Vec<_> = parts
        .iter()
        .map(|part| (&part.path, part.modified.is_some()))
        .collect();
    assert_eq!(parts, [(&between, false), (&later, true)]);
    fixture.stop(2, &session, &begun);
    assert_eq!(drain(&fixture).reads_of(&later), 1);
}

// REQ-CAPTURE-005 (ARCHITECTURE section 5.3): a file that was changed less than two seconds before it was read can be
// changed again without another time, and one that a link has taken the place of can be anything. Both are read again.
#[test]
fn a_file_whose_time_says_nothing_is_read_again() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let place = format!("c/2026/11/03/{}", names(CODEX_ID)[0]);
    let transcript = fixture.place(&place, CODEX);
    // `place` gives every file this time.
    let changed = 1_790_000_000_000_000_000;
    let read = |number: u64, now: u64| {
        fixture.stop(number, &session, &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = now;
        fixture.drain_with(&mut machine);
        let is_known = captured(&fixture, &session).modified.is_some();
        (machine.reads_of(&transcript), is_known)
    };
    assert_eq!(read(1, changed + 1_999_999_999), (1, false));
    assert_eq!(read(2, changed + 2_000_000_000), (1, true));
    assert_eq!(read(3, changed + 3_000_000_000), (0, true));
    let elsewhere = fixture.place("c/elsewhere.jsonl", CODEX);
    std::fs::remove_file(&transcript).unwrap();
    std::os::unix::fs::symlink(elsewhere, &transcript).unwrap();
    assert_eq!(read(4, changed + 4_000_000_000), (1, false));
}

// REQ-CAPTURE-010: the same for a thread that another one started.
#[test]
fn a_sub_session_of_several_files_is_one_transcript() {
    let fixture = Fixture::with_store("sha1");
    let main = codex(CODEX_ID);
    let transcript = fixture.place(&format!("c/2026/11/03/{}", names(CODEX_ID)[0]), CODEX);
    let [first, second] = names(CODEX_SUB_ID);
    fixture.place(&format!("c/2026/11/03/{first}"), CODEX_SUB);
    fixture.place(&format!("c/2026/11/05/{second}"), next(CODEX_SUB));
    fixture.stop(1, &main, &transcript);
    drain(&fixture);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.stored(&main), [CODEX]);
    let whole = [CODEX_SUB.to_string(), next(CODEX_SUB)].concat();
    assert_eq!(fixture.stored(&codex(CODEX_SUB_ID)), [whole]);
    assert_eq!(fixture.ledger().sessions().len(), 2);
}

fn log_line(session: &SessionKey, what: &str) -> String {
    format!("drain-capture {what} session={}", session.id().as_str())
}

// REQ-CAPTURE-005: a compressed file beside the plain one of the same name says nothing more. Alone it cannot be read, and
// then the transcript is one that is not there.
#[test]
fn a_compressed_file_counts_only_without_the_plain_one() {
    let session = codex(CODEX_ID);
    let place = format!("c/2026/11/03/{}", names(CODEX_ID)[0]);
    for is_alone in [false, true] {
        let fixture = Fixture::with_store("sha1");
        // It takes no part of the limit either.
        fixture.configure("register.maxTranscriptBytes", &CODEX.len().to_string());
        let begun = fixture.place(&place, CODEX);
        fixture.place(&format!("{place}.zst"), "\u{28}\u{b5}/\u{fd}");
        if is_alone {
            std::fs::remove_file(&begun).unwrap();
        }
        fixture.stop(1, &session, &begun);
        drain(&fixture);
        let line = is_alone.then(|| log_line(&session, "missing events=1 tries=1"));
        assert_eq!(fixture.logged(), Vec::from_iter(line));
        assert_eq!(fixture.stored(&session).len(), usize::from(!is_alone));
    }
}

// REQ-CAPTURE-005, FORMATS section 6: `captured` names the first file of a thread, wherever it lies, and by the path that
// the event has when that leads there through a link.
#[test]
fn a_thread_is_known_by_its_first_file() {
    let session = codex(CODEX_ID);
    let [first, second] = names(CODEX_ID);
    for (has_next, way) in [(true, "archived_sessions"), (false, "way")] {
        let fixture = Fixture::with_store("sha1");
        let named = if has_next {
            fixture.place(&format!("c/2026/11/05/{second}"), next(CODEX));
            fixture.place(&format!("home/.codex/{way}/{first}"), CODEX)
        } else {
            let begun = fixture.place(&format!("c/2026/11/03/{first}"), CODEX);
            let day = begun.strip_suffix(&format!("/{first}")).unwrap();
            let link = fixture.of_agent(&format!("home/.codex/{way}"));
            std::os::unix::fs::symlink(day, &link).unwrap();
            format!("{link}/{first}")
        };
        fixture.stop(1, &session, &named);
        drain(&fixture);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let id = session.id();
        let captured = format!("{}/state/captured/{}", fixture.register(), id.as_str());
        let captured = std::fs::read_to_string(captured).unwrap();
        assert!(
            captured.contains(&format!("\"path\":\"{named}\"")),
            "{captured}"
        );
    }
}

// REQ-CAPTURE-008: files that do not belong together are nothing of which a part may be captured. Somebody can put them
// right, so it is tried three times like any other failure.
#[test]
fn files_that_are_not_one_thread_are_not_captured() {
    let other = next(CODEX).replace(CODEX_ID, CODEX_SUB_ID);
    let same_time = CODEX.replace("Be brief.", "Be quick.");
    let [first, second] = names(CODEX_ID);
    let packed = format!("{second}.zst");
    for (what, begun, file, text) in [
        ("of another thread", &first, &second, &other),
        ("of the same time", &first, &second, &same_time),
        (
            "packed",
            &first,
            &packed,
            &"\u{28}\u{b5}/\u{fd}".to_string(),
        ),
        ("no beginning", &second, &second, &next(CODEX)),
    ] {
        let fixture = Fixture::with_store("sha1");
        let session = codex(CODEX_ID);
        let begun = fixture.place(&format!("c/2026/11/03/{begun}"), CODEX);
        fixture.place(&format!("c/2026/11/05/{file}"), text);
        fixture.stop(1, &session, &begun);
        for tries in 1..=3 {
            drain(&fixture);
            let line = log_line(&session, &format!("parts events=1 tries={tries}"));
            assert_eq!(fixture.logged().last(), Some(&line), "{what}");
        }
        assert_eq!(fixture.names("events/failed"), [name(1)], "{what}");
        assert_eq!(fixture.refs(), "", "{what}");
    }
}

// REQ-NFR-004: the limit is for the whole transcript.
#[test]
fn the_limit_is_for_all_files_of_a_thread() {
    let whole = CODEX.len() + next(CODEX).len();
    for (limit, is_captured) in [(whole, true), (whole - 1, false)] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.maxTranscriptBytes", &limit.to_string());
        let session = codex(CODEX_ID);
        let [first, second] = names(CODEX_ID);
        let begun = fixture.place(&format!("c/2026/11/03/{first}"), CODEX);
        fixture.place(&format!("c/2026/11/05/{second}"), next(CODEX));
        fixture.stop(1, &session, &begun);
        drain(&fixture);
        assert_eq!(fixture.stored(&session).len(), usize::from(is_captured));
        let line = (!is_captured).then(|| log_line(&session, "too-large"));
        assert_eq!(fixture.logged(), Vec::from_iter(line));
        assert_eq!(fixture.queued(), [""; 0]);
    }
}
