//! The event names and event files of `docs/spec/vectors/local.json` through `register_core::event`.

use register_core::event::{Body, Event, EventName, Parsed, parse};
use register_core::json::{self, Json, Limits};
use register_core::record::Rewrite;
use register_kernel::hex;

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/local.json"
));

/// The entries of one list of a section of the vector file; there is at least one.
fn vectors(section: &str, list: &str) -> Vec<Json> {
    let file = json::parse(VECTORS.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let list_of = file.get(section).unwrap().get(list).unwrap();
    let entries = list_of.as_array().unwrap().to_vec();
    assert!(!entries.is_empty(), "no vectors under {section}.{list}");
    entries
}

fn field<'a>(entry: &'a Json, key: &str) -> &'a str {
    entry.get(key).unwrap().as_str().unwrap()
}

fn number(entry: &Json, key: &str) -> u64 {
    entry.get(key).unwrap().as_u64().unwrap()
}

/// The bytes of an event file. The vectors write no bytes as `-`.
fn bytes(entry: &Json) -> Vec<u8> {
    match field(entry, "hex") {
        "-" => Vec::new(),
        text => hex::decode(text).unwrap(),
    }
}

// REQ-CAPTURE-009
#[test]
fn every_name_is_judged_as_stated() {
    for entry in vectors("names", "valid") {
        let text = field(&entry, "name");
        let time = field(&entry, "time").parse().unwrap();
        let process = u32::try_from(number(&entry, "pid")).unwrap();
        let counter = u32::try_from(number(&entry, "n")).unwrap();
        let name = EventName::new(time, process, counter).unwrap();
        assert_eq!(EventName::parse(text), Some(name), "{text}");
        assert_eq!(name.to_string(), text);
    }
    for entry in vectors("names", "invalid") {
        let text = entry.as_str().unwrap();
        assert_eq!(EventName::parse(text), None, "{text:?}");
    }
    let sorted = vectors("names", "sorted");
    let names = sorted.iter().map(|name| name.as_str().unwrap());
    let names: Vec<_> = names.map(|name| EventName::parse(name).unwrap()).collect();
    assert!(names.len() > 1 && names.is_sorted_by(|a, b| a < b));
}

/// Checks each part of the event against the value that the vector states.
fn assert_says(event: &Event, value: &Json, note: &str) {
    let (t, at) = match event.body() {
        Body::Commit(commit) => {
            assert_eq!(commit.commit.as_str(), field(value, "commit"), "{note}");
            assert_eq!(commit.worktree.as_str(), field(value, "worktree"), "{note}");
            let stated = value.get("markers").unwrap().as_array().unwrap().iter();
            let stated = stated.map(|marker| {
                let session = marker.get("session").map(|name| name.as_str().unwrap());
                (field(marker, "provider"), session)
            });
            let markers = commit.markers.as_map().iter();
            let markers =
                markers.map(|(provider, session)| (provider.as_str(), session.as_deref()));
            assert!(markers.eq(stated), "{note}");
            ("commit", commit.at)
        }
        Body::Rewrite(rewrite) => {
            assert_eq!(
                rewrite.worktree.as_str(),
                field(value, "worktree"),
                "{note}"
            );
            let how = match rewrite.how {
                Rewrite::Amend => "amend",
                Rewrite::Rebase => "rebase",
            };
            assert_eq!(how, field(value, "how"), "{note}");
            let stated = value.get("pairs").unwrap().as_array().unwrap().iter();
            let stated = stated.map(|pair| {
                let pair = pair.as_array().unwrap();
                assert_eq!(pair.len(), 2);
                (pair[0].as_str().unwrap(), pair[1].as_str().unwrap())
            });
            let pairs = rewrite.pairs.as_slice().iter();
            let pairs = pairs.map(|(old, new)| (old.as_str(), new.as_str()));
            assert!(pairs.eq(stated), "{note}");
            ("rewrite", rewrite.at)
        }
        Body::Session(session) => {
            let key = &session.session;
            assert_eq!(key.provider(), field(value, "provider"), "{note}");
            assert_eq!(key.native(), field(value, "native"), "{note}");
            assert_eq!(session.phase.as_str(), field(value, "phase"), "{note}");
            assert_eq!(
                session.transcript.as_str(),
                field(value, "transcript"),
                "{note}"
            );
            assert_eq!(session.cwd.as_str(), field(value, "cwd"), "{note}");
            let stated = value
                .get("also")
                .and_then(Json::as_array)
                .unwrap_or_default();
            let paths = session.also.iter().map(|path| path.as_str());
            assert!(
                paths.eq(stated.iter().map(|path| path.as_str().unwrap())),
                "{note}"
            );
            let tag = match session.phase {
                register_core::event::Phase::ChildEnd => "child-end",
                _ => "session",
            };
            (tag, session.at)
        }
        Body::Pushed(pushed) => {
            assert_eq!(pushed.remote.as_str(), field(value, "remote"), "{note}");
            if let Some(expected) = value.get("updates") {
                let ids: Vec<_> = expected
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_str().unwrap())
                    .collect();
                assert_eq!(pushed.updates.as_ref().unwrap().as_slice(), ids, "{note}");
            } else {
                assert!(pushed.updates.is_none(), "{note}");
            }
            ("pushed", pushed.at)
        }
    };
    assert_eq!(t, field(value, "t"), "{note}");
    assert_eq!(at.seconds(), number(value, "at"), "{note}");
}

// REQ-CAPTURE-009, REQ-STORE-003
#[test]
fn every_accepted_event_says_what_is_stated_and_keeps_its_bytes() {
    for entry in vectors("events", "accepted") {
        let (note, bytes) = (field(&entry, "note"), bytes(&entry));
        let event = match parse(&bytes) {
            Ok(Parsed::Known(event)) => event,
            other => panic!("{note}: {other:?}"),
        };
        assert_eq!(event.encode(), bytes, "{note}");
        assert_says(&event, entry.get("value").unwrap(), note);
        assert_eq!(Event::new(event.body().clone()), Ok(event), "{note}");
    }
}

// REQ-NFR-007
#[test]
fn every_newer_event_is_told_from_damage() {
    for entry in vectors("events", "newer") {
        let note = field(&entry, "note");
        assert_eq!(parse(&bytes(&entry)), Ok(Parsed::Newer), "{note}");
    }
}

// REQ-NFR-008
#[test]
fn every_refused_event_is_an_error() {
    for entry in vectors("events", "refused") {
        let note = field(&entry, "note");
        assert!(parse(&bytes(&entry)).is_err(), "{note}");
    }
}
