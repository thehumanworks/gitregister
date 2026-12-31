//! The state files of `docs/spec/vectors/local.json`.

use register_core::drain::{Packed, Parsed, SessionFacts, SessionState, StateError, Tried};
use register_core::event::{self, Body, Event};
use register_core::json::{self, Json, Limits};
use register_kernel::hex;

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/local.json"
));

fn vectors(place: &[&str]) -> Vec<Json> {
    let mut found = json::parse(VECTORS.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    for key in place {
        found = found.get(key).unwrap().clone();
    }
    let entries = found.as_array().unwrap().to_vec();
    assert!(!entries.is_empty());
    entries
}

fn field<'a>(entry: &'a Json, key: &str) -> &'a str {
    entry.get(key).unwrap().as_str().unwrap()
}

fn bytes(entry: &Json, key: &str) -> Vec<u8> {
    match field(entry, key) {
        "-" => Vec::new(),
        text => hex::decode(text).unwrap(),
    }
}

/// What the reader of the type that `t` names makes of the bytes, as the bytes that it writes again.
fn read_again(t: &str, bytes: &[u8]) -> Result<Parsed<Vec<u8>>, StateError> {
    fn again<T>(parsed: Parsed<T>, encode: impl Fn(&T) -> Option<Vec<u8>>) -> Parsed<Vec<u8>> {
        match parsed {
            Parsed::Known(value) => Parsed::Known(encode(&value).unwrap()),
            Parsed::Newer => Parsed::Newer,
        }
    }
    match t {
        "facts" => SessionFacts::parse(bytes).map(|one| again(one, SessionFacts::encode)),
        "packed" => Packed::parse(bytes).map(|one| again(one, Packed::encode)),
        "tried" => Tried::parse(bytes).map(|one| again(one, Tried::encode)),
        "session-state" => SessionState::parse(bytes).map(|one| again(one, SessionState::encode)),
        other => panic!("no reader for {other}"),
    }
}

/// The type that the vector is about: that of its bytes, which are JSON even where they are refused.
fn type_of(bytes: &[u8]) -> String {
    let value = json::parse(bytes, Limits::TRANSCRIPT_LINE).unwrap();
    field(&value, "t").to_string()
}

// REQ-CAPTURE-009 (FORMATS section 6)
#[test]
fn every_fold_gives_the_stated_bytes_in_every_order() {
    for entry in vectors(&["folds"]) {
        let note = field(&entry, "note");
        let events = entry.get("events").unwrap().as_array().unwrap().iter();
        let events = events.map(|event| match event::parse(&bytes(event, "hex")) {
            Ok(event::Parsed::Known(event)) => session(&event),
            other => panic!("{note}: {other:?}"),
        });
        let events: Vec<event::Session> = events.collect();
        let state = bytes(&entry, "state_hex");
        for start in 0..events.len() {
            let turned = || events.iter().cycle().skip(start).take(events.len());
            let backwards: Vec<_> = turned().collect();
            let folds = [
                SessionState::fold(None, turned()),
                SessionState::fold(None, backwards.into_iter().rev()),
            ];
            for folded in folds.map(Option::unwrap) {
                assert_eq!(folded.encode().unwrap(), state, "{note}");
                assert_eq!(SessionState::parse(&state), Ok(Parsed::Known(folded)));
            }
        }
    }
}

fn session(event: &Event) -> event::Session {
    match event.body() {
        Body::Session(session) => session.clone(),
        other => panic!("{other:?}"),
    }
}

// REQ-NFR-007
#[test]
fn every_accepted_state_keeps_its_bytes() {
    for entry in vectors(&["states", "accepted"]) {
        let (note, bytes) = (field(&entry, "note"), bytes(&entry, "hex"));
        let again = read_again(&type_of(&bytes), &bytes);
        assert_eq!(again, Ok(Parsed::Known(bytes)), "{note}");
    }
}

// REQ-NFR-008
#[test]
fn every_refused_state_is_an_error() {
    for entry in vectors(&["states", "refused"]) {
        let (note, bytes) = (field(&entry, "note"), bytes(&entry, "hex"));
        assert!(read_again(&type_of(&bytes), &bytes).is_err(), "{note}");
    }
}

// REQ-NFR-007: every accepted state and fold, with another version, another type and one byte more.
#[test]
fn a_newer_state_is_told_from_damage() {
    let mut states: Vec<Vec<u8>> = Vec::new();
    for entry in vectors(&["states", "accepted"]) {
        states.push(bytes(&entry, "hex"));
    }
    for entry in vectors(&["folds"]) {
        states.push(bytes(&entry, "state_hex"));
    }
    for bytes in states {
        let t = type_of(&bytes);
        let text = String::from_utf8(bytes).unwrap();
        let with = |from: &str, to: &str| {
            assert!(text.contains(from));
            read_again(&t, text.replace(from, to).as_bytes())
        };
        let typed = format!("\"t\":\"{t}\"");
        let version = if text.contains("\"v\":2,") {
            "\"v\":2"
        } else {
            "\"v\":1"
        };
        let newer = if t == "tried" { "\"v\":3" } else { "\"v\":2" };
        assert_eq!(with(version, newer), Ok(Parsed::Newer));
        assert_eq!(with(&typed, "\"t\":\"not-known-yet\""), Ok(Parsed::Newer));
        assert_eq!(with(version, "\"v\":0"), Err(StateError::BadField("v")));
        // A type of version 1 in the place of another one is damage.
        let others = [
            "captured", "commit", "consent", "pushed", "rewrite", "session", "sharing", "since",
        ];
        for other in others {
            let other = format!("\"t\":\"{other}\"");
            let other_type = if version == "\"v\":2" {
                Ok(Parsed::Newer)
            } else {
                Err(StateError::BadField("t"))
            };
            assert_eq!(with(&typed, &other), other_type);
        }
        assert_eq!(with(&typed, "\"t\":\"-\""), Err(StateError::BadField("t")));
        let more = with(version, &format!("{version},\"w\":1"));
        assert_eq!(more, Err(StateError::NotExact));
        assert!(matches!(
            read_again(&t, format!("{text} ").as_bytes()),
            Err(StateError::NotCanonical(_))
        ));
    }
}

// REQ-NFR-006, REQ-CAPTURE-008: an error names the key and says what to do, and shows nothing of the file.
#[test]
fn the_errors_say_what_is_wrong_and_no_content() {
    let refused = |bytes: &[u8]| Tried::parse(bytes).unwrap_err().to_string();
    let field = refused(br#"{"decided":[],"events":{"sentinel":1},"t":"tried","v":1}"#);
    assert!(
        field.contains("`events`") && field.contains("delete the file"),
        "{field}"
    );
    let key = refused(br#"{"decided":[],"events":{},"sentinel":1,"t":"tried","v":1}"#);
    assert!(
        key.contains("unknown key") && key.contains("delete the file"),
        "{key}"
    );
    let bytes = refused(b"sentinel");
    assert!(!bytes.is_empty());
    for text in [field, key, bytes] {
        assert!(!text.contains("sentinel"), "{text}");
    }
}

// REQ-CAPTURE-008, REQ-NFR-007. FORMATS section 6. All numbers the drain can
// record have a single representation, including the largest.
#[test]
fn the_weight_of_the_store_has_one_encoding() {
    for (kib, text) in [
        (0, r#"{"kib":0,"t":"packed","v":1}"#),
        (102401, r#"{"kib":102401,"t":"packed","v":1}"#),
        (
            9_007_199_254_740_991,
            r#"{"kib":9007199254740991,"t":"packed","v":1}"#,
        ),
    ] {
        let packed = Packed::weigh(kib, 0, 0, 0);
        assert_eq!(packed.encode().unwrap(), text.as_bytes());
        assert_eq!(Packed::parse(text.as_bytes()), Ok(Parsed::Known(packed)));
        assert_eq!(
            read_again("packed", text.as_bytes()),
            Ok(Parsed::Known(text.as_bytes().to_vec()))
        );
        assert_eq!(
            Tried::parse(text.as_bytes()),
            Err(StateError::BadField("t"))
        );
    }
    for bad in [
        "",
        r#"{"t":"packed","v":1}"#,
        r#"{"kib":-1,"t":"packed","v":1}"#,
        r#"{"kib":"1","t":"packed","v":1}"#,
        r#"{"kib":9007199254740992,"t":"packed","v":1}"#,
        r#"{"kib":1,"t":"tried","v":1}"#,
        r#"{"kib":1,"t":"packed","v":1,"w":0}"#,
        r#"{"t":"packed","v":1,"kib":1}"#,
        r#"{"kib":1,"t":"packed","v":0}"#,
    ] {
        assert!(Packed::parse(bad.as_bytes()).is_err(), "{bad}");
    }
    assert_eq!(
        Packed::parse(br#"{"kib":"new","t":"packed","v":2}"#),
        Ok(Parsed::Newer)
    );
}
