//! Properties of `register_core::record` over generated records and bytes.

mod support;

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::record::{
    Body, Evidence, Forge, Link, LinkKind, Manifest, Parsed, Prompt, Provider, Record, Rewrite,
    Scope, SessionBody, SessionEntry, SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo,
    Void, derive_prompt, derive_title, parse,
};
use register_kernel::sha256;
use support::{Rng, check};

const CASES: u64 = 6000;
const MAX_SIZE: usize = 40;
const MAX_INT: u64 = 9_007_199_254_740_991;
const PROVIDERS: &[&str] = &["claude-code", "codex", "x", "a0-9z"];

fn hex(rng: &mut Rng, len: usize) -> String {
    (0..len)
        .map(|_| char::from(*rng.pick(b"0123456789abcdef")))
        .collect()
}

fn commit(rng: &mut Rng, len: usize) -> CommitId {
    CommitId::new(&hex(rng, len)).unwrap()
}

fn snapshot(rng: &mut Rng) -> SnapshotId {
    SnapshotId::new(&hex(rng, 64)).unwrap()
}

fn time(rng: &mut Rng) -> Time {
    Time::new(rng.next() % 100_000_000_000).unwrap()
}

/// A number of any magnitude up to `max`; small ones and `max` itself come up often.
fn number(rng: &mut Rng, max: u64) -> u64 {
    match rng.below(8) {
        0 => max,
        _ => (rng.next() >> rng.below(64)) % (max + 1),
    }
}

fn session(rng: &mut Rng, provider: &str) -> SessionKey {
    let native = word(rng, b"azAZ09._-", 128);
    SessionKey::new(&format!("{provider}:{native}")).unwrap()
}

/// One to `max` of the given characters, seldom more than 20.
fn word(rng: &mut Rng, alphabet: &[u8], max: usize) -> String {
    let max = if rng.below(8) == 0 { max } else { max.min(20) };
    let len = 1 + rng.below(max);
    (0..len).map(|_| char::from(*rng.pick(alphabet))).collect()
}

fn link(rng: &mut Rng, size: usize) -> Link {
    let provider = *rng.pick(PROVIDERS);
    let len = *rng.pick(&[40, 64]);
    let files = Evidence::Files(1 + number(rng, 99_998) as u32);
    let env = Evidence::Env(provider.to_string());
    let forge = *rng.pick(&[Forge::GitHub, Forge::GitLab]);
    let forge = Evidence::Forge(forge, 1 + number(rng, MAX_INT - 1));
    let rewrite = Evidence::Rewrite(*rng.pick(&[Rewrite::Amend, Rewrite::Rebase]));
    let (kind, mut evidence, has_origin) = match rng.below(9) {
        0 => (LinkKind::Agent, vec![env], false),
        1 => (LinkKind::Agent, vec![Evidence::ToolCommit], false),
        2 => (LinkKind::Agent, vec![env, Evidence::ToolCommit], false),
        3 => (
            LinkKind::Agent,
            vec![Evidence::ToolCommit, Evidence::Scan],
            false,
        ),
        4 => (LinkKind::Assisted, vec![files.clone()], false),
        5 => (LinkKind::Rewritten, vec![rewrite], true),
        6 => (LinkKind::Derived, vec![Evidence::Trailer], false),
        7 => {
            let copied = [forge, Evidence::PatchId, Evidence::Range];
            (LinkKind::Derived, vec![rng.pick(&copied).clone()], true)
        }
        _ => (LinkKind::Manual, vec![], false),
    };
    if kind == LinkKind::Agent && rng.below(2) == 0 {
        evidence.push(files);
    }
    if kind == LinkKind::Assisted && rng.below(2) == 0 {
        evidence.push(Evidence::Scan);
    }
    // The order that a caller gives does not matter, nor does a repeat.
    if !evidence.is_empty() && rng.below(2) == 0 {
        let repeat = rng.pick(&evidence).clone();
        evidence.insert(0, repeat);
    }
    let after = match kind {
        LinkKind::Manual => (0..rng.below(size.min(16) + 1))
            .map(|_| RecordId::new(&hex(rng, 64)).unwrap())
            .collect(),
        _ => vec![],
    };
    let of = commit(rng, len);
    let origin = has_origin.then(|| commit(rng, len));
    let key = session(rng, provider);
    Link::new(of, key, kind, evidence, origin, after, time(rng)).unwrap()
}

fn provider_field(rng: &mut Rng) -> Option<String> {
    let text = word(rng, b"azAZ09._:@+-", 63);
    (rng.below(3) > 0).then(|| format!("m{text}"))
}

fn session_body(rng: &mut Rng, size: usize) -> SessionBody {
    let kind = *rng.pick(PROVIDERS);
    let [agent, client, model, version] = [(); 4].map(|()| provider_field(rng));
    let provider = Provider::new(
        kind,
        agent.as_deref(),
        client.as_deref(),
        model.as_deref(),
        version.as_deref(),
    );
    let [prompts, responses, tools, redactions, tokens] = [(); 5].map(|()| number(rng, MAX_INT));
    let tokens = (rng.below(2) == 0).then_some(tokens);
    let (a, b) = (time(rng), time(rng));
    let format = word(rng, b"az09-", 32);
    let key = session(rng, kind);
    let parent = (rng.below(2) == 0).then(|| session(rng, kind));
    SessionBody::new(SessionParts {
        parent: parent.filter(|parent| *parent != key),
        session: key,
        provider: provider.unwrap(),
        started: (rng.below(3) > 0).then_some(a.min(b)),
        ended: a.max(b),
        stats: Stats::new(StatsParts {
            prompts,
            responses,
            tools,
            redactions,
            tokens,
        })
        .unwrap(),
        transcript: TranscriptInfo::new(number(rng, MAX_INT), &format, &hex(rng, 64)).unwrap(),
        replaces: (0..rng.below(size.min(16) + 1))
            .map(|_| snapshot(rng))
            .collect(),
        scope: *rng.pick(&[Scope::Repo, Scope::Mixed]),
    })
    .unwrap()
}

fn record(rng: &mut Rng, size: usize) -> Record {
    let provider = *rng.pick(PROVIDERS);
    let body = match rng.below(6) {
        0 => Body::Void(Void::new(
            commit(rng, 40),
            session(rng, provider),
            time(rng),
        )),
        1 => {
            let target = (rng.below(2) == 0).then(|| snapshot(rng));
            Body::Tombstone(Tombstone::new(session(rng, provider), target, time(rng)))
        }
        2 | 3 => {
            let id = snapshot(rng);
            Body::Session(SessionEntry::new(id, session_body(rng, size)).unwrap())
        }
        _ => Body::Link(link(rng, size)),
    };
    Record::new(body).unwrap()
}

/// Text with much white space, control characters and characters of several bytes.
fn text(rng: &mut Rng, size: usize) -> String {
    let len = rng.below(size * 12);
    (0..len)
        .map(|_| match rng.below(8) {
            0 => ' ',
            1 => *rng.pick(&[
                '\t', '\n', '\r', '\0', '\u{7f}', '\u{85}', '\u{a0}', '\u{3000}',
            ]),
            2 => *rng.pick(&['\u{e9}', '\u{20ac}', '\u{1f980}', '"', '\\']),
            _ => char::from(b'a' + rng.below(26) as u8),
        })
        .collect()
}

fn is_title(text: &str) -> bool {
    (1..=200).contains(&text.len())
        && !text.starts_with(' ')
        && !text.ends_with(' ')
        && text.chars().all(|c| c >= ' ' && c != '\u{7f}')
}

/// `parse` gives a record only for the bytes that the record encodes to, and it says all that is in them: what it holds
/// makes the same record.
fn known_records_are_their_bytes(bytes: &[u8]) -> bool {
    match parse(bytes) {
        Ok(Parsed::Known(record)) => {
            record.encode() == bytes
                && record.id().as_str() == sha256::hex_digest(bytes)
                && Record::new(record.body().clone()) == Ok(record)
        }
        Ok(Parsed::Unknown { v, .. }) => v > 0,
        Err(_) => true,
    }
}

// REQ-STORE-006, REQ-LEDGER-001, REQ-NFR-008
#[test]
fn a_record_survives_encode_and_parse() {
    check(CASES, MAX_SIZE, record, |record| {
        let id = sha256::hex_digest(record.encode());
        record.id().as_str() == id
            && record.path().ends_with(&format!("/{id}"))
            && parse(record.encode()) == Ok(Parsed::Known(record.clone()))
    });
}

// REQ-STORE-006
#[test]
fn a_manifest_survives_encode_and_parse() {
    let manifest = |rng: &mut Rng, size: usize| {
        let title = derive_title(&text(rng, size));
        let prompt = derive_prompt(&prompt_text(rng, size));
        Manifest::with_prompt(session_body(rng, size), title, prompt).unwrap()
    };
    check(CASES, MAX_SIZE, manifest, |manifest| {
        let entry = Record::new(Body::Session(manifest.entry().clone())).unwrap();
        manifest.snapshot_id().as_str() == sha256::hex_digest(manifest.encode())
            && Manifest::parse(manifest.encode()).as_ref() == Ok(manifest)
            && parse(entry.encode()) == Ok(Parsed::Known(entry))
    });
}

// REQ-NFR-008
#[test]
fn a_changed_record_is_refused_or_is_another_record() {
    let changed = |rng: &mut Rng, size: usize| {
        let mut bytes = record(rng, size).encode().to_vec();
        let at = rng.below(bytes.len());
        let byte = match rng.below(2) {
            0 => rng.below(256) as u8,
            // A character that is common in records keeps more of the changed ones canonical.
            _ => *rng.pick(b"0123456789abcdefghijklmnopqrstuvwxyz-:.\",[]{}"),
        };
        match rng.below(3) {
            0 => bytes[at] = byte,
            1 => bytes.insert(at, byte),
            _ => drop(bytes.remove(at)),
        }
        bytes
    };
    check(4 * CASES, MAX_SIZE, changed, |bytes| {
        let as_manifest = Manifest::parse(bytes);
        known_records_are_their_bytes(bytes) && as_manifest.is_err()
    });
}

// REQ-NFR-008
#[test]
fn no_bytes_make_parse_panic() {
    let bytes = |rng: &mut Rng, size: usize| -> Vec<u8> {
        (0..rng.below(size + 1))
            .flat_map(|_| match rng.below(3) {
                0 => vec![rng.below(256) as u8],
                _ => rng
                    .pick(&[
                        "{",
                        "}",
                        "[",
                        "]",
                        ",",
                        ":",
                        "\"",
                        "\"t\":",
                        "\"v\":",
                        "\"link\"",
                        "\"void\"",
                        "\"note\"",
                        "1",
                        "2",
                        "{\"t\":\"void\",\"v\":1}",
                    ])
                    .as_bytes()
                    .to_vec(),
            })
            .collect()
    };
    check(4 * CASES, MAX_SIZE, bytes, |bytes| {
        let manifest = Manifest::parse(bytes);
        known_records_are_their_bytes(bytes)
            && manifest.is_ok_and(|m| m.encode() == bytes) == Manifest::parse(bytes).is_ok()
    });
}

// REQ-NFR-008
#[test]
fn a_derived_title_is_a_title_and_derives_itself() {
    check(CASES, MAX_SIZE, text, |text| match derive_title(text) {
        Some(title) => is_title(&title) && derive_title(&title) == Some(title),
        // Every other character that the generator makes is one of these.
        None => {
            !text.contains(|c: char| c.is_ascii_graphic() || "\u{e9}\u{20ac}\u{1f980}".contains(c))
        }
    });
}

/// A text of up to a few thousand bytes, whose length is often near the 1,024 bytes that a manifest keeps.
fn prompt_text(rng: &mut Rng, size: usize) -> String {
    let filled = match rng.below(8) {
        0 => {
            let blanks = [' ', '\n', '\r', '\0', '\u{85}', '\u{3000}'];
            return (0..rng.below(size)).map(|_| *rng.pick(&blanks)).collect();
        }
        1 => 0,
        2 => rng.below(4_000),
        _ => 1_024 - rng.below(size + 1).min(20),
    };
    let start = text(rng, size.min(6));
    let filled = "x".repeat(filled.saturating_sub(start.trim().len()));
    start + &filled + &text(rng, size) + &text(rng, size)
}

/// The rule of FORMATS section 4 for the start of a prompt, with the lists as it writes them.
fn is_start(start: &str) -> bool {
    let whitespace = |c: char| {
        let code = u32::from(c);
        (0x09..=0x0d).contains(&code)
            || (0x2000..=0x200a).contains(&code)
            || [
                0x20, 0x85, 0xa0, 0x1680, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
            ]
            .contains(&code)
    };
    let control = |c: char| c != '\n' && matches!(u32::from(c), 0..=0x1f | 0x7f..=0x9f);
    (1..=1_024).contains(&start.len())
        && !start.contains(control)
        && !start.starts_with(whitespace)
        && !start.ends_with(whitespace)
}

// REQ-QUERY-001, REQ-NFR-008: what is derived is valid by the rule and by the reader, and a start that is the whole prompt
// gives itself again.
#[test]
fn a_derived_prompt_is_valid_and_derives_itself() {
    let seen = std::cell::Cell::new([0; 3]);
    check(2 * CASES, MAX_SIZE, prompt_text, |text| {
        let mut counts = seen.get();
        let holds = match derive_prompt(text) {
            None => {
                counts[0] += 1;
                derive_title(text).is_none()
            }
            Some(prompt) => {
                let (start, bytes) = (prompt.start(), prompt.bytes());
                let is_whole = bytes == start.len() as u64;
                counts[1 + usize::from(is_whole)] += 1;
                is_start(start)
                    && (is_whole || bytes > 1_024)
                    && bytes >= start.len() as u64
                    && bytes <= text.len() as u64
                    && Prompt::new(start.to_string(), bytes).as_ref() == Ok(&prompt)
                    && derive_prompt(start).is_some_and(|again| {
                        again.start() == start && again.bytes() == start.len() as u64
                    })
            }
        };
        seen.set(counts);
        holds
    });
    let seen = seen.get();
    assert!(seen.iter().all(|count| *count > 100), "{seen:?}");
}

// REQ-PRIV-005
#[test]
fn what_clean_gives_is_a_provider_field() {
    check(CASES, MAX_SIZE, text, |text| match Provider::clean(text) {
        Some(field) => {
            field.chars().count() == text.chars().count()
                && Provider::new("codex", None, None, Some(&field), None).is_ok()
        }
        None => Provider::new("codex", None, None, Some(text), None).is_err(),
    });
}
