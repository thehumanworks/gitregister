//! The ancestors, the root and the family of a session through `register_core::ledger`: the cases of
//! `docs/spec/vectors/families.json`, and properties over generated ledgers.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::{self, Json, Limits};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{
    Body, Provider, Record, Scope, SessionBody, SessionEntry, SessionParts, Stats, StatsParts,
    Tombstone, TranscriptInfo,
};
use register_kernel::names::{LedgerPath, ledger_path};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/families.json"
));

const CASES: u64 = 3_000;
/// Enough sessions for a line of ancestors that is too long.
const MAX_SIZE: usize = 24;

/// The ancestors of each session that has an entry, from the parent up to the root.
type Lines = BTreeMap<SessionKey, Vec<SessionKey>>;

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

/// A snapshot ID. A smaller number has a smaller ID.
fn snapshot(number: usize) -> SnapshotId {
    SnapshotId::new(&format!("{number:064x}")).unwrap()
}

/// The entry of a snapshot of `session`. `bytes` is there to give one snapshot several entries.
fn entry(session: &str, parent: Option<&str>, number: usize, bytes: u64) -> Record {
    let session = key(session);
    let parent = parent.map(|native| key(&format!("{}:{native}", session.provider())));
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        parent,
        started: None,
        ended: Time::new(1).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "x", &hex_digest(b"")).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let entry = SessionEntry::new(snapshot(number), body.unwrap()).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

fn ledger<'a>(records: impl IntoIterator<Item = &'a Record>) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        ledger.insert(record.clone());
    }
    ledger
}

fn lines(ledger: &Ledger) -> Lines {
    let states = ledger.sessions().into_iter();
    let sessions = states.map(|state| state.session().clone());
    sessions
        .map(|session| {
            let line = ledger.ancestors(&session).into_iter().cloned().collect();
            (session, line)
        })
        .collect()
}

/// The roots and the families are what the lines say, a family in key order.
fn all_fit(ledger: &Ledger, lines: &Lines) -> bool {
    let mut families: BTreeMap<&SessionKey, Vec<&SessionKey>> = BTreeMap::new();
    for (session, line) in lines {
        let root = line.last().unwrap_or(session);
        if ledger.root(session) != root {
            return false;
        }
        families.entry(root).or_default().push(session);
    }
    let of_one = |session| families.get(session).cloned().unwrap_or_default();
    ledger.families() == families
        && lines
            .keys()
            .all(|session| ledger.family(session) == of_one(session))
}

// REQ-CAPTURE-010
#[test]
fn every_case_of_the_vectors_has_its_roots_lines_and_families() {
    let file = json::parse(VECTORS.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let cases = file.get("cases").unwrap().as_array().unwrap();
    assert_eq!(cases.len(), 10);
    let mut longest = 0;
    for case in cases {
        let name = case.get("name").unwrap().as_str().unwrap();
        let sessions = case.get("sessions").unwrap().as_array().unwrap();
        let mut parents = BTreeMap::new();
        let mut records = Vec::new();
        for one in sessions {
            let session = one.get("session").unwrap().as_str().unwrap();
            let parent = match one.get("parent").unwrap() {
                Json::Null => None,
                native => Some(native.as_str().unwrap()),
            };
            parents.insert(key(session), parent);
            records.push(entry(session, parent, 0, 0));
        }
        let ledger = ledger(&records);
        let Json::Object(roots) = case.get("roots").unwrap() else {
            panic!("{name}: the roots are not an object");
        };
        assert_eq!(roots.len(), records.len(), "{name}");
        // The line of a session is what lies between it and the root that the vector states.
        let mut expected = Lines::new();
        for (session, root) in roots {
            let (session, root) = (key(session), key(root.as_str().unwrap()));
            assert_eq!(ledger.root(&session), &root, "{name}: {session:?}");
            let mut line: Vec<SessionKey> = Vec::new();
            while line.last().unwrap_or(&session) != &root {
                let at = line.last().unwrap_or(&session);
                let parent = parents[at].unwrap();
                line.push(key(&format!("{}:{parent}", session.provider())));
            }
            longest = longest.max(line.len());
            expected.insert(session, line);
        }
        assert_eq!(lines(&ledger), expected, "{name}");
        assert!(all_fit(&ledger, &expected), "{name}");
    }
    assert_eq!(longest, 16);
}

// REQ-CAPTURE-010: the parent comes first and the root last.
#[test]
fn the_ancestors_go_from_the_parent_to_the_root() {
    let ledger = ledger(&[
        entry("p:a", None, 0, 0),
        entry("p:b", Some("a"), 0, 0),
        entry("p:c", Some("b"), 0, 0),
        entry("p:x", None, 0, 0),
    ]);
    let (a, b, c, x) = (key("p:a"), key("p:b"), key("p:c"), key("p:x"));
    assert_eq!(ledger.ancestors(&c), [&b, &a]);
    assert_eq!(ledger.ancestors(&b), [&a]);
    assert!(ledger.ancestors(&a).is_empty());
    let expected = BTreeMap::from([(&a, vec![&a, &b, &c]), (&x, vec![&x])]);
    assert_eq!(ledger.families(), expected);
    // One that is no root has no family.
    assert!(ledger.family(&b).is_empty());
}

// REQ-CAPTURE-010
#[test]
fn a_session_without_an_entry_is_its_own_root_and_no_member() {
    let tombstone = Tombstone::new(key("p:gone"), None, Time::new(1).unwrap());
    let ledger = ledger(&[
        entry("p:child", Some("absent"), 0, 0),
        entry("p:other", Some("gone"), 0, 0),
        Record::new(Body::Tombstone(tombstone)).unwrap(),
    ]);
    for (session, is_member) in [
        ("p:child", true),
        ("p:other", true),
        ("p:absent", false),
        ("p:gone", false),
    ] {
        let session = key(session);
        assert!(ledger.ancestors(&session).is_empty());
        assert_eq!(ledger.root(&session), &session);
        let family = ledger.family(&session);
        assert_eq!(family, vec![&session; usize::from(is_member)]);
    }
    assert_eq!(ledger.families().len(), 2);
    let (empty, absent) = (Ledger::new(), key("p:absent"));
    assert_eq!(empty.root(&absent), &absent);
    assert!(empty.families().is_empty() && empty.family(&absent).is_empty());
}

/// All orders of some items.
fn orders<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.is_empty() {
        return vec![vec![]];
    }
    let mut all = Vec::new();
    for first in 0..items.len() {
        let mut rest = items.to_vec();
        let item = rest.remove(first);
        for mut order in orders(&rest) {
            order.insert(0, item.clone());
            all.push(order);
        }
    }
    all
}

// REQ-CAPTURE-010: entries that disagree, in every order in which a ledger can get them, and merged from two.
#[test]
fn the_smallest_snapshot_id_settles_a_disagreement() {
    for (stated, root) in [
        ([Some("a"), Some("b"), None], "p:a"),
        ([Some("b"), None, Some("a")], "p:b"),
        ([None, Some("a"), Some("b")], "p:x"),
    ] {
        let parents = [entry("p:a", None, 9, 0), entry("p:b", None, 9, 0)];
        // The bytes change the record IDs, so that these are in another order than the snapshot IDs for some.
        for bytes in 0..8 {
            let entries = [0, 1, 2].map(|number| entry("p:x", stated[number], number, bytes));
            for order in orders(&entries) {
                let whole = ledger(parents.iter().chain(&order));
                assert_eq!(whole.root(&key("p:x")), &key(root));
                let (one, two) = (
                    ledger(&order[..1]),
                    ledger(parents.iter().chain(&order[1..])),
                );
                let merged = one.merge(&two).unwrap();
                assert_eq!(merged.root(&key("p:x")), &key(root));
                assert!(all_fit(&merged, &lines(&merged)));
            }
        }
    }
}

// REQ-CAPTURE-010: when the entries of one snapshot disagree, all clones still have to find one root.
#[test]
fn the_smallest_record_id_settles_a_disagreement_about_one_snapshot() {
    let parents = [entry("p:a", None, 0, 0), entry("p:b", None, 0, 0)];
    let mut seen = BTreeSet::new();
    for bytes in 0..16 {
        let (one, two) = (
            entry("p:x", Some("a"), 5, bytes),
            entry("p:x", Some("b"), 5, bytes),
        );
        let root = if one.id() < two.id() { "p:a" } else { "p:b" };
        seen.insert(root);
        for order in [[&one, &two], [&two, &one]] {
            let ledger = ledger(parents.iter().chain(order));
            assert_eq!(ledger.root(&key("p:x")), &key(root));
            assert_eq!(ledger.family(&key(root)).len(), 2);
        }
    }
    assert_eq!(seen.len(), 2, "both orders of the record IDs occur");
}

// REQ-CAPTURE-010, REQ-NFR-007: an entry that this version cannot read states nothing.
#[test]
fn an_entry_of_a_newer_format_does_not_count() {
    let newer = r#"{"parent":"a","session":"p:b","t":"session","v":2}"#;
    let b = key("p:b");
    let path = ledger_path(LedgerPath::Session {
        session: b.id().as_str(),
        record: &hex_digest(newer.as_bytes()),
    });
    let path = path.unwrap();
    let known = ledger(&[entry("p:a", None, 0, 0), entry("p:c", Some("b"), 0, 0)]);
    let files = known.files().chain([(path.as_str(), newer.as_bytes())]);
    let with_newer = Ledger::read(files.map(|(path, bytes)| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    }))
    .unwrap();
    assert_eq!(with_newer.unknown_format(), 1);
    for session in ["p:b", "p:c"] {
        assert_eq!(with_newer.root(&key(session)), &key(session));
    }
    assert!(with_newer.family(&b).is_empty());
}

/// What an entry of the generated ledgers says: the session, its parent and the snapshot.
type Said = (String, Option<String>, usize);

/// Entries of up to `size` sessions of two providers. Some are lines of ancestors with a break or a loop here and
/// there, and the others have any parents.
fn said(rng: &mut Rng, size: usize) -> Vec<Said> {
    let is_line = rng.below(2) == 0;
    let mut all = Vec::new();
    for number in 0..size {
        let provider = match is_line {
            true => "p",
            false => *rng.pick(&["p", "p", "q"]),
        };
        let entries = 1 + rng.below(8) / 6;
        for _ in 0..entries {
            let parent = match rng.below(if is_line { 40 } else { 4 }) {
                0 => None,
                1 => Some(rng.below(size + 2)),
                _ if is_line => number.checked_sub(1),
                _ => Some(rng.below(number + 1)),
            };
            let parent = parent.filter(|parent| *parent != number);
            all.push((
                format!("{provider}:s{number}"),
                parent.map(|parent| format!("s{parent}")),
                rng.below(5),
            ));
        }
    }
    // Some sessions have no entry.
    if all.len() > 1 && rng.below(3) == 0 {
        all.remove(rng.below(all.len()));
    }
    all
}

fn records(said: &[Said]) -> Vec<Record> {
    let record = |(session, parent, number): &Said| entry(session, parent.as_deref(), *number, 0);
    said.iter().map(record).collect()
}

/// The lines by a second statement of the rule, which keeps the sessions that it has passed.
fn expected_lines(said: &[Said]) -> Lines {
    let mut parents: BTreeMap<&str, (usize, String, Option<String>)> = BTreeMap::new();
    for one @ (session, parent, number) in said {
        let id = records(from_ref(one))[0].id().as_str().to_string();
        let provider = session.split(':').next().unwrap();
        let parent = parent.as_ref().map(|native| format!("{provider}:{native}"));
        let candidate = (*number, id, parent);
        let settled = parents.entry(session).or_insert_with(|| candidate.clone());
        if candidate < *settled {
            *settled = candidate;
        }
    }
    let line = |session: &str| {
        let mut passed = vec![session.to_string()];
        loop {
            match &parents[passed.last().unwrap().as_str()].2 {
                Some(parent) if parents.contains_key(parent.as_str()) => {
                    if passed.contains(parent) || passed.len() > 16 {
                        return vec![];
                    }
                    passed.push(parent.clone());
                }
                _ => return passed[1..].iter().map(|one| key(one)).collect(),
            }
        }
    };
    let sessions = parents.keys();
    sessions
        .map(|session| (key(session), line(session)))
        .collect()
}

// REQ-CAPTURE-010
#[test]
fn lines_roots_and_families_follow_the_rule() {
    check(CASES, MAX_SIZE, said, |said| {
        let ledger = ledger(&records(said));
        let lines = lines(&ledger);
        let is_sound = |session: &SessionKey| {
            let root = ledger.root(session);
            session.provider() == root.provider() && ledger.root(root) == root
        };
        lines == expected_lines(said) && lines.keys().all(is_sound) && all_fit(&ledger, &lines)
    });
}

// REQ-CAPTURE-010: the generated ledgers have what the rule is about.
#[test]
fn the_generated_ledgers_have_lines_that_are_too_long_and_long_enough() {
    let (mut longest, mut cut_off) = (0, 0);
    for seed in 0..CASES {
        let said = said(&mut Rng::new(seed), MAX_SIZE);
        let lines = lines(&ledger(&records(&said)));
        let length = |session: &str| lines.get(&key(session)).map(Vec::len);
        longest = longest.max(lines.values().map(Vec::len).max().unwrap());
        cut_off += usize::from(length("p:s16") == Some(16) && length("p:s17") == Some(0));
    }
    assert!(longest == 16 && cut_off > 50, "{longest} {cut_off}");
}

// REQ-CAPTURE-010: a session that nobody names as parent joins a family and changes no other.
#[test]
fn a_session_that_nobody_names_changes_no_other_root() {
    let generate = |rng: &mut Rng, size| {
        let parent = (rng.below(4) > 0).then(|| format!("s{}", rng.below(size)));
        (said(rng, size), ("p:new".to_string(), parent, 0))
    };
    check(CASES, MAX_SIZE, generate, |(said, new)| {
        let mut ledger = ledger(&records(said));
        let before = lines(&ledger);
        ledger.insert(records(from_ref(new))[0].clone());
        let mut after = lines(&ledger);
        after.remove(&key("p:new")).is_some() && after == before
    });
}

// REQ-CAPTURE-010: records stay, so a purge or a scrub splits no family.
#[test]
fn a_purge_changes_no_root() {
    let generate = |rng: &mut Rng, size| {
        let target = (rng.below(3) == 0).then(|| rng.below(5));
        (said(rng, size), rng.below(size), target)
    };
    check(CASES, MAX_SIZE, generate, |(said, purged, target)| {
        let mut ledger = ledger(&records(said));
        let before = lines(&ledger);
        let session = &said[purged % said.len()].0;
        let tombstone = Tombstone::new(key(session), target.map(snapshot), Time::new(1).unwrap());
        ledger.insert(Record::new(Body::Tombstone(tombstone)).unwrap());
        lines(&ledger) == before && all_fit(&ledger, &before)
    });
}

// REQ-CAPTURE-010
#[test]
fn the_order_of_insertion_changes_no_root() {
    let generate = |rng: &mut Rng, size| {
        let said = said(rng, size);
        let mut shuffled = said.clone();
        for last in (1..shuffled.len()).rev() {
            shuffled.swap(last, rng.below(last + 1));
        }
        (said, shuffled)
    };
    check(CASES, MAX_SIZE, generate, |(said, shuffled)| {
        lines(&ledger(&records(said))) == lines(&ledger(&records(shuffled)))
    });
}
