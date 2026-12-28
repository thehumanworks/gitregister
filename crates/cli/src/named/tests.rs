//! Which session a name means, for random ledgers and names.

use std::cell::RefCell;
use std::collections::BTreeMap;

use register_core::ids::Time;
use register_core::record::{Body, Evidence, Link, LinkKind, Record, Tombstone, Void};
use register_kernel::sha256::hex_digest;

use super::*;

// REQ-LINK-009: a message stays readable however many sessions fit.
#[test]
fn at_most_ten_sessions_are_listed() {
    let keys = |count| -> Vec<SessionKey> {
        let keys = (0..count).map(|number| SessionKey::new(&format!("codex:{number}")));
        keys.map(Option::unwrap).collect()
    };
    let ten = ambiguous("abcdef01", &keys(10));
    assert!(ten.starts_with("'abcdef01' is the start of the IDs of 10 sessions: codex:0 ("));
    assert!(
        ten.contains("codex:9 (") && !ten.contains(" more. "),
        "{ten}"
    );
    let eleven = ambiguous("abcdef01", &keys(11));
    assert!(eleven.contains("), and 1 more. Give the key"), "{eleven}");
    assert!(eleven.contains("codex:9 (") && !eleven.contains("codex:10"));
}

/// A seeded xorshift generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// A number below `bound`.
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % bound as u64) as usize
    }

    fn pick<'a, T>(&mut self, choices: &'a [T]) -> &'a T {
        &choices[self.below(choices.len())]
    }
}

/// The session ID of a key, not asked from the code under test.
fn id_of(key: &str) -> String {
    hex_digest(key.as_bytes())
}

/// The keys of up to `size` sessions. Many of them are alike: in the digits of their IDs, in the agent's own ID, or in one
/// of the first and the other of the second.
fn keys(rng: &mut Rng, size: usize) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for _ in 0..size {
        let native = match rng.below(8) {
            // The IDs of these two have the same first eight digits.
            0..=2 => rng.pick(&["143489", "203769"]).to_string(),
            3 => format!("run_4242{}", rng.below(30)),
            4 => format!("3f9a0c1d-{:04x}-41d4", rng.below(3)),
            5 => format!("{}F9A0C1D{}", rng.below(3), rng.below(3)),
            // The agent's own ID begins as the session ID of another session, up to all of it.
            6 if !keys.is_empty() => {
                let id = id_of(rng.pick(&keys));
                let more = rng.pick(&["", "-x", "0"]);
                format!("{}{more}", &id[..8 + rng.below(57)])
            }
            _ => hex_digest(&[rng.below(4) as u8])[..8 + rng.below(8)].to_string(),
        };
        let agent = if rng.below(4) == 0 {
            "my-agent"
        } else {
            "codex"
        };
        keys.push(format!("{agent}:{native}"));
    }
    keys.sort();
    keys.dedup();
    keys
}

/// A record about a session: of its links, of a withdrawal in advance, or of its purge.
fn record(rng: &mut Rng, key: &str) -> Record {
    let key = SessionKey::new(key).unwrap();
    let commit = CommitId::new(&hex_digest(&[rng.below(3) as u8])[..40]).unwrap();
    let at = Time::new(1_766_430_000).unwrap();
    let body = match rng.below(3) {
        0 => {
            let evidence = vec![Evidence::ToolCommit];
            let link = Link::new(commit, key, LinkKind::Agent, evidence, None, vec![], at);
            Body::Link(link.unwrap())
        }
        1 => Body::Void(Void::new(commit, key, at)),
        _ => Body::Tombstone(Tombstone::new(key, None, at)),
    };
    Record::new(body).unwrap()
}

/// What somebody types: most of the time the start of something that a session has.
fn name(rng: &mut Rng, keys: &[String]) -> String {
    let key = rng.pick(keys);
    let whole = match rng.below(2) {
        0 => id_of(key),
        _ => key.split_once(':').unwrap().1.to_string(),
    };
    let length = match rng.below(4) {
        0 => whole.len(),
        1 => 8,
        _ => 6 + rng.below(12),
    };
    let start = &whole[..length.min(whole.len())];
    match rng.below(10) {
        0 => start.to_ascii_uppercase(),
        1 => format!("{start}{}", rng.pick(&["0", "z", "-", "é", " "])),
        _ => start.to_string(),
    }
}

/// What the property found, by the kind of case.
type Seen = RefCell<BTreeMap<&'static str, usize>>;

/// Whether a name of a random ledger of up to `size` sessions means what it has to. Which sessions fit is said here by the
/// words of the requirement alone.
fn holds(seed: u64, size: usize, seen: &Seen) -> Result<(), String> {
    let rng = &mut Rng::new(seed);
    let keys = keys(rng, size);
    let mut ledger = Ledger::new();
    for key in &keys {
        ledger.insert(record(rng, key));
    }
    let name = name(rng, &keys);
    let is_hex = name.chars().all(|c| c.is_ascii_hexdigit());
    let is_long = name.chars().count() >= 8;
    let by_digits =
        |key: &&String| is_long && is_hex && id_of(key).starts_with(&name.to_ascii_lowercase());
    let by_own =
        |key: &&String| is_long && key.split_once(':').unwrap().1.starts_with(name.as_str());
    let digits: Vec<&String> = keys.iter().filter(by_digits).collect();
    let own: Vec<&String> = keys.iter().filter(by_own).collect();
    let fitting: BTreeSet<&String> = digits.iter().chain(&own).copied().collect();

    let taken = parse(&name, "gitregister").and_then(|name| name.among(&ledger, "gitregister"));
    let (kind, is_right) = match (&fitting.iter().collect::<Vec<_>>()[..], &taken) {
        ([], Err(said)) if is_long => ("none", said.contains("'gitregister sessions'")),
        ([], Err(said)) => ("short", said.contains("does not name a session")),
        ([one], Ok(key)) if digits.is_empty() => ("own ID", key.as_str() == one.as_str()),
        ([one], Ok(key)) => ("digits", key.as_str() == one.as_str()),
        (several @ [_, _, ..], Err(said)) => {
            let kind = match (digits.len(), own.len()) {
                (0, _) => "several own IDs",
                (_, 0) => "several digits",
                _ => "of both",
            };
            let is_listed = several.iter().all(|key| said.contains(key.as_str()));
            (kind, is_listed)
        }
        _ => ("wrong", false),
    };
    *seen.borrow_mut().entry(kind).or_default() += 1;
    match is_right {
        true => Ok(()),
        false => Err(format!(
            "'{name}' among {keys:?} gave {taken:?}, and {fitting:?} fit"
        )),
    }
}

// REQ-QUERY-010: a name is taken when exactly one session fits it, by the digits of its session ID and by the agent's own ID
// together, and it is that one. When several fit, all are listed.
#[test]
fn a_name_that_is_taken_fits_exactly_one_session() {
    const CASES: u64 = 10_000;
    let seen = Seen::default();
    for seed in 0..CASES {
        let size = 1 + seed as usize % 9;
        if let Err(problem) = holds(seed, size, &seen) {
            // The smallest ledger of this seed that fails says it best.
            let smaller = (1..size).find_map(|size| holds(seed, size, &seen).err());
            panic!("seed {seed}: {}", smaller.unwrap_or(problem));
        }
    }
    // Every kind of case came up often enough to say something.
    let seen = seen.into_inner();
    for kind in [
        "none",
        "short",
        "own ID",
        "digits",
        "several own IDs",
        "several digits",
        "of both",
    ] {
        let count = seen.get(kind).copied().unwrap_or_default();
        assert!(count as u64 >= CASES / 200, "{kind}: {seen:?}");
    }
}
