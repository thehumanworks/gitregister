//! K6: names, paths and refs.

use register_kernel::names::*;
use register_kernel::redact::is_kind;

use crate::CASES;
use crate::support::{Rng, check, smaller_bytes};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";

// The grammars of FORMATS sections 2 to 4, written a second time in another way.

fn only(text: &str, sets: &[&str]) -> bool {
    text.chars().all(|c| sets.iter().any(|set| set.contains(c)))
}

fn hex(text: &str, lengths: &[usize]) -> bool {
    lengths.contains(&text.chars().count()) && only(text, &[DIGITS, "abcdef"])
}

fn remote(text: &str) -> bool {
    (1..=64).contains(&text.chars().count())
        && only(text, &[LOWER, UPPER, DIGITS, "._-"])
        && !text.starts_with(['.', '-'])
        && !text.contains("..")
        && !text.ends_with('.')
        && !text.ends_with(".lock")
}

fn provider(text: &str) -> bool {
    (1..=32).contains(&text.chars().count())
        && only(text, &[LOWER, DIGITS, "-"])
        && text.trim_matches('-') == text
}

fn native_id(text: &str) -> bool {
    (1..=128).contains(&text.chars().count()) && only(text, &[LOWER, UPPER, DIGITS, "._-"])
}

fn record_type(text: &str) -> bool {
    (1..=16).contains(&text.chars().count()) && only(text, &[LOWER])
}

fn class(text: &str) -> bool {
    record_type(text) && !["format"].contains(&text)
}

fn kind(text: &str) -> bool {
    (1..=24).contains(&text.chars().count()) && only(text, &[LOWER, DIGITS, "-"])
}

fn session_key(text: &str) -> bool {
    matches!(text.split(':').collect::<Vec<_>>()[..], [p, n] if provider(p) && native_id(n))
}

fn fan_out(dir: &str, id: &str) -> bool {
    dir == id.chars().take(2).collect::<String>()
}

fn record_path(text: &str) -> bool {
    matches!(text.split('/').collect::<Vec<_>>()[..], [name, dir, key, record]
        if class(name) && hex(key, &[40, 64]) && fan_out(dir, key) && hex(record, &[64]))
}

fn ledger_grammar(text: &str) -> bool {
    let known = match text.split('/').collect::<Vec<_>>()[..] {
        ["links" | "voids", ..] => true,
        ["sessions" | "tombstones", _, key, _] => hex(key, &[64]),
        _ => false,
    };
    known && record_path(text)
}

fn session_grammar(text: &str) -> bool {
    matches!(text.split('/').collect::<Vec<_>>()[..], ["snapshots", id, "manifest" | "transcript"]
        if hex(id, &[64]))
}

fn session_ref_grammar(text: &str) -> bool {
    matches!(text.split('/').collect::<Vec<_>>()[..], ["refs", "register", "sessions", dir, id]
        if hex(id, &[64]) && fan_out(dir, id))
}

fn remote_session_ref_grammar(name: &str, text: &str) -> bool {
    matches!(text.split('/').collect::<Vec<_>>()[..],
        ["refs", "register", "remotes", found, "sessions", dir, id]
            if found == name && remote(found) && hex(id, &[64]) && fan_out(dir, id))
}

/// What holds for every built name, so that Git can take it neither for an option nor for a way up.
fn harmless(name: &str) -> bool {
    !name.contains("..")
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('-'))
}

fn random_hex(rng: &mut Rng, len: usize) -> String {
    (0..len)
        .map(|_| char::from(rng.pick(b"0123456789abcdef")))
        .collect()
}

fn random_commit(rng: &mut Rng) -> String {
    let len = rng.pick(&[40, 64]);
    random_hex(rng, len)
}

/// Text near the grammars: mostly allowed characters, and the things that are allowed only in places.
fn random_name(rng: &mut Rng) -> String {
    const PIECES: &[&str] = &[
        "a", "b", "z", "Z", "A", "0", "9", "-", "_", ".", "..", ".lock", "lock", ":", "/", " ",
        "é", "\0", "`", "{", "[", "@", "~", "claude", "origin", "format",
    ];
    // Without the last kinds of piece most texts are valid for one grammar or another.
    let kinds = rng.pick(&[3, 7, 13, PIECES.len()]);
    let mut text: String = (0..rng.below(6))
        .map(|_| rng.pick(&PIECES[..kinds]))
        .collect();
    // Around each length limit.
    if rng.below(3) == 0 {
        let length = rng.pick(&[16, 24, 32, 64, 128]) + rng.below(3);
        let after_first = text.chars().next().map_or(0, char::len_utf8);
        while text.len() + 1 < length {
            text.insert(after_first, 'a');
        }
    }
    text
}

fn random_remote(rng: &mut Rng) -> String {
    loop {
        let name = random_name(rng);
        if remote(&name) {
            return name;
        }
    }
}

/// `text` with one byte changed, added or removed.
fn mutate(rng: &mut Rng, text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let new = match rng.below(3) {
        0 => rng.byte(),
        _ => rng.pick(b"0123456789abcdefg/.-A"),
    };
    let at = rng.below(bytes.len());
    match rng.below(4) {
        0 | 1 => bytes[at] = new,
        2 => bytes.insert(rng.below(bytes.len() + 1), new),
        _ => {
            bytes.remove(at);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn smaller_text(text: &str) -> Vec<String> {
    let variants = smaller_bytes(text.as_bytes()).into_iter();
    variants
        .filter_map(|bytes| String::from_utf8(bytes).ok())
        .collect()
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k6_built_names_parse_back_and_match_their_grammar() {
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let case = (
            random_commit(rng),
            random_hex(rng, 64),
            random_hex(rng, 64),
            random_remote(rng),
        );
        check(
            seed,
            case,
            |_| vec![],
            |(commit, session, record, name)| {
                let link = LedgerPath::Link { commit, record };
                let void = LedgerPath::Void { commit, record };
                let entry = LedgerPath::Session { session, record };
                let tombstone = LedgerPath::Tombstone { session, record };
                let ledger = [
                    (link, "links", commit),
                    (void, "voids", commit),
                    (entry, "sessions", session),
                    (tombstone, "tombstones", session),
                ];
                let ledger_holds = ledger.iter().all(|&(path, class, key)| {
                    let built = ledger_path(path).unwrap();
                    built.starts_with(class)
                        && ledger_grammar(&built)
                        && harmless(&built)
                        && parse_ledger_path(&built) == Some(path)
                        && parse_record_path(&built) == Some(RecordPath { class, key, record })
                });
                let snapshots = [
                    (SessionPath::Manifest { snapshot: session }, "/manifest"),
                    (SessionPath::Transcript { snapshot: session }, "/transcript"),
                ];
                let snapshots_hold = snapshots.iter().all(|&(path, end)| {
                    let built = session_path(path).unwrap();
                    built.ends_with(end)
                        && session_grammar(&built)
                        && harmless(&built)
                        && parse_session_path(&built) == Some(path)
                });
                let local = session_ref(session).unwrap();
                let tracking = remote_session_ref(name, session).unwrap();
                let tracking_ledger = remote_ledger_ref(name).unwrap();
                ledger_holds
                    && snapshots_hold
                    && session_ref_grammar(&local)
                    && harmless(&local)
                    && parse_session_ref(&local) == Some(session)
                    && remote_session_ref_grammar(name, &tracking)
                    && harmless(&tracking)
                    && parse_remote_session_ref(name, &tracking) == Some(session)
                    && tracking_ledger == format!("refs/register/remotes/{name}/ledger")
                    && harmless(&tracking_ledger)
            },
        );
    }
}

/// Each parser accepts `text` exactly when the grammar does, and its builder gives `text` back.
fn parsers_agree(name: &str, text: &str) -> bool {
    let ledger = parse_ledger_path(text);
    let session = parse_session_path(text);
    let record = parse_record_path(text);
    let local = parse_session_ref(text);
    let tracking = parse_remote_session_ref(name, text);
    ledger.is_some() == ledger_grammar(text)
        && ledger.is_none_or(|path| ledger_path(path).as_deref() == Some(text))
        && session.is_some() == session_grammar(text)
        && session.is_none_or(|path| session_path(path).as_deref() == Some(text))
        && record.is_some() == record_path(text)
        && record.is_none_or(|RecordPath { class, key, record }| {
            format!("{class}/{}/{key}/{record}", &key[..2]) == text
        })
        && local.is_some() == session_ref_grammar(text)
        && local.is_none_or(|id| session_ref(id).as_deref() == Some(text))
        && tracking.is_some() == remote_session_ref_grammar(name, text)
        && tracking.is_none_or(|id| remote_session_ref(name, id).as_deref() == Some(text))
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k6_parsers_accept_only_what_a_builder_writes() {
    let mut accepted = [0; 5];
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let name = random_remote(rng);
        let (commit, id, record) = (random_commit(rng), random_hex(rng, 64), random_hex(rng, 64));
        let valid = match rng.below(9) {
            0 => format!("links/{}/{commit}/{record}", &commit[..2]),
            1 => format!("voids/{}/{commit}/{record}", &commit[..2]),
            2 => format!("sessions/{}/{commit}/{record}", &commit[..2]),
            3 => format!("tombstones/{}/{commit}/{record}", &commit[..2]),
            4 => format!("snapshots/{id}/{}", rng.pick(&["manifest", "transcript"])),
            5 => format!("refs/register/sessions/{}/{id}", &id[..2]),
            6 => format!("refs/register/remotes/{name}/sessions/{}/{id}", &id[..2]),
            7 => {
                let class = rng.pick(&["format", "forma", "formats", "note"]);
                format!("{class}/{}/{commit}/{record}", &commit[..2])
            }
            _ => random_name(rng) + "/",
        };
        let text = if rng.below(8) == 0 {
            valid
        } else {
            mutate(rng, &valid)
        };
        check(
            seed,
            text.clone(),
            |text| smaller_text(text),
            |text| parsers_agree(&name, text),
        );
        let parsed = [
            parse_ledger_path(&text).is_some(),
            parse_record_path(&text).is_some(),
            parse_session_path(&text).is_some(),
            parse_session_ref(&text).is_some(),
            parse_remote_session_ref(&name, &text).is_some(),
        ];
        for (count, parsed) in accepted.iter_mut().zip(parsed) {
            *count += u32::from(parsed);
        }
    }
    // The property says little about refused text, so every parser has to accept some.
    assert!(accepted.iter().all(|&count| count > 100), "{accepted:?}");
}

// REQ-NFR-008, REQ-VER-002
#[test]
fn k6_validators_accept_exactly_their_grammar() {
    type Validator = fn(&str) -> bool;
    let validators: [(Validator, Validator); 8] = [
        (is_remote_name, remote),
        (is_provider, provider),
        (is_native_id, native_id),
        (is_class, class),
        (is_record_type, record_type),
        (is_kind, kind),
        (is_commit_id, |text| hex(text, &[40, 64])),
        (is_hash_id, |text| hex(text, &[64])),
    ];
    let mut accepted = [0; 8];
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let text = match rng.below(4) {
            0 => {
                let id = random_commit(rng);
                if rng.below(2) == 0 {
                    id
                } else {
                    mutate(rng, &id)
                }
            }
            1 => random_name(rng) + ":" + &random_name(rng),
            _ => random_name(rng),
        };
        check(
            seed,
            text.clone(),
            |text| smaller_text(text),
            |text| {
                validators
                    .iter()
                    .all(|(real, model)| real(text) == model(text))
                    && split_session_key(text).is_some() == session_key(text)
                    && session_id(text).is_some() == session_key(text)
                    && split_session_key(text).is_none_or(|(p, n)| format!("{p}:{n}") == *text)
            },
        );
        for (count, (real, _)) in accepted.iter_mut().zip(validators) {
            *count += u32::from(real(&text));
        }
    }
    assert!(accepted.iter().all(|&count| count > 100), "{accepted:?}");
}
