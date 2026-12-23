//! Properties of `register_core::ledger` over generated ledgers and trees.
//!
//! The records come from few commits, sessions, snapshots and times, so that they meet often.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::ledger::{
    Content, Leaf, Ledger, LogicalLink, MODE_FILE, Pair, SessionState, TreeError, TreeProblem,
};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Provider, Record, Rewrite, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::limits::{MAX_CANONICAL_BYTES, MAX_TIME};
use register_kernel::names::{LEDGER_FORMAT, LedgerPath, ledger_path};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const CASES: u64 = 10_000;
const MAX_SIZE: usize = 14;

const COMMITS: [&str; 3] = [
    "3f786850e387550fdab836ed7e6dc881de23001b",
    "3f786850e387550fdab836ed7e6dc881de23001c",
    "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
];
const SESSIONS: [&str; 2] = ["codex:a", "claude-code:b"];
/// The times of records are 0 to 4 after this, and those of commands too.
const START: u64 = 1_766_430_000;

/// How many records there are to choose from. They are made once, which takes most of the time.
const POOL: u64 = 3000;

/// A file that a ledger can have.
#[derive(Debug, PartialEq)]
struct File {
    bytes: Vec<u8>,
    /// What the bytes say, unless that is of unknown format.
    record: Option<Record>,
}

/// The files of a ledger tree without `format`, by path.
type Files = BTreeMap<&'static str, &'static File>;

fn commit(rng: &mut Rng) -> CommitId {
    CommitId::new(rng.pick(&COMMITS)).unwrap()
}

fn session(rng: &mut Rng) -> SessionKey {
    SessionKey::new(rng.pick(&SESSIONS)).unwrap()
}

fn time(rng: &mut Rng) -> Time {
    Time::new(START + rng.below(5) as u64).unwrap()
}

/// The time of a void: one of `time`, or seldom the latest that there is.
fn void_time(rng: &mut Rng) -> Time {
    match rng.below(8) {
        0 => Time::new(MAX_TIME).unwrap(),
        _ => time(rng),
    }
}

fn snapshot(rng: &mut Rng) -> SnapshotId {
    SnapshotId::new(&hex_digest(&[rng.below(5) as u8])).unwrap()
}

fn void(commit: &CommitId, session: &SessionKey, at: Time) -> Record {
    Record::new(Body::Void(Void::new(commit.clone(), session.clone(), at))).unwrap()
}

/// A manual link that answers voids of its pair (also ones that nobody has written), and seldom of another.
fn manual(rng: &mut Rng) -> Link {
    let (of, key) = (commit(rng), session(rng));
    let from = rng.below(7);
    let mut after: Vec<RecordId> = (from..from + rng.below(4))
        .map(|second| {
            let at = Time::new(START + second as u64).unwrap();
            void(&of, &key, at).id().clone()
        })
        .collect();
    if rng.below(4) == 0 {
        let latest = void(&of, &key, Time::new(MAX_TIME).unwrap());
        after.push(latest.id().clone());
    }
    if rng.below(6) == 0 {
        let other = void(&commit(rng), &session(rng), time(rng));
        after.push(other.id().clone());
    }
    Link::new(of, key, LinkKind::Manual, vec![], None, after, time(rng)).unwrap()
}

fn observation(rng: &mut Rng) -> Link {
    let (of, key) = (commit(rng), session(rng));
    let env = Evidence::Env(key.provider().to_string());
    let files = Evidence::Files(1 + rng.below(2) as u32);
    let rewrite = Evidence::Rewrite(*rng.pick(&[Rewrite::Amend, Rewrite::Rebase]));
    let (kind, evidence) = match rng.below(9) {
        0 => (LinkKind::Agent, vec![env]),
        1 => (LinkKind::Agent, vec![env, Evidence::ToolCommit]),
        2 => (LinkKind::Agent, vec![Evidence::ToolCommit, files]),
        3 => (LinkKind::Agent, vec![Evidence::ToolCommit, Evidence::Scan]),
        4 => (LinkKind::Assisted, vec![files]),
        5 => (LinkKind::Assisted, vec![files, Evidence::Scan]),
        6 => (LinkKind::Derived, vec![Evidence::Trailer]),
        7 => (LinkKind::Derived, vec![Evidence::Range]),
        _ => (LinkKind::Rewritten, vec![rewrite]),
    };
    let is_copied = kind == LinkKind::Rewritten || evidence == [Evidence::Range];
    let origin = is_copied.then(|| {
        let digit = *rng.pick(&["1", "2"]);
        CommitId::new(&digit.repeat(of.as_str().len())).unwrap()
    });
    Link::new(of, key, kind, evidence, origin, vec![], time(rng)).unwrap()
}

fn entry(rng: &mut Rng) -> SessionEntry {
    let key = session(rng);
    let id = snapshot(rng);
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let replaces = (0..rng.below(3)).map(|_| snapshot(rng));
    let replaces = replaces.filter(|old| *old != id).collect();
    let bytes = rng.below(3) as u64;
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(key.provider(), None, None, None, None).unwrap(),
        session: key,
        parent: None,
        started: None,
        ended: Time::new(START).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "x", &hex_digest(b"")).unwrap(),
        replaces,
        scope: Scope::Repo,
    });
    SessionEntry::new(id, body.unwrap()).unwrap()
}

fn record(rng: &mut Rng) -> Record {
    Record::new(match rng.below(20) {
        0..4 => Body::Void(Void::new(commit(rng), session(rng), void_time(rng))),
        4..9 => Body::Link(manual(rng)),
        9..13 => Body::Link(observation(rng)),
        13..19 => Body::Session(entry(rng)),
        _ => {
            let target = (rng.below(4) > 0).then(|| snapshot(rng));
            Body::Tombstone(Tombstone::new(session(rng), target, time(rng)))
        }
    })
    .unwrap()
}

/// A record of unknown format at its path.
fn newer(rng: &mut Rng) -> (String, Vec<u8>) {
    let (of, key) = (commit(rng), session(rng));
    let (of, session) = (of.as_str(), key.id().as_str());
    let key = key.as_str();
    let n = rng.below(3);
    let text = match rng.below(4) {
        0 => format!(r#"{{"commit":"{of}","n":{n},"t":"link","v":2}}"#),
        1 => format!(r#"{{"commit":"{of}","n":{n},"t":"void","v":2}}"#),
        2 => format!(r#"{{"n":{n},"session":"{key}","t":"tombstone","v":2}}"#),
        _ => {
            let bytes = format!(r#"{{"n":{n},"t":"note","v":1}}"#).into_bytes();
            let class = rng.pick(&["aa", "note"]);
            let path = format!("{class}/{}/{of}/{}", &of[..2], hex_digest(&bytes));
            return (path, bytes);
        }
    };
    let record = &hex_digest(text.as_bytes());
    let path = if text.contains("link") {
        LedgerPath::Link { commit: of, record }
    } else if text.contains("void") {
        LedgerPath::Void { commit: of, record }
    } else {
        LedgerPath::Tombstone { session, record }
    };
    (ledger_path(path).unwrap(), text.into_bytes())
}

fn pool() -> &'static [(String, File)] {
    static FILES: OnceLock<Vec<(String, File)>> = OnceLock::new();
    FILES.get_or_init(|| {
        let make = |seed| {
            let mut rng = Rng::new(seed);
            if rng.below(10) == 0 {
                let (path, bytes) = newer(&mut rng);
                return (
                    path,
                    File {
                        bytes,
                        record: None,
                    },
                );
            }
            let record = record(&mut rng);
            let bytes = record.encode().to_vec();
            let path = record.path().to_string();
            (
                path,
                File {
                    bytes,
                    record: Some(record),
                },
            )
        };
        (0..POOL).map(make).collect()
    })
}

fn files(rng: &mut Rng, size: usize) -> Files {
    let count = rng.below(size + 1);
    let chosen = (0..count).map(|_| rng.pick(pool()));
    chosen.map(|(path, file)| (path.as_str(), file)).collect()
}

fn leaf<'a>(path: &'a str, bytes: &'a [u8]) -> Leaf<'a> {
    Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    }
}

fn read(files: &Files) -> Ledger {
    let leaves = files.iter().map(|(path, file)| leaf(path, &file.bytes));
    Ledger::read(leaves.chain([leaf("format", LEDGER_FORMAT)])).unwrap()
}

/// The ledger that `read` gives, made without parsing the records that are known.
/// `a_ledger_survives_files_and_read` says that it is the same.
fn build(files: &Files) -> Ledger {
    let is_unknown = |file: &&'static File| file.record.is_none();
    let unknown: Files = files
        .iter()
        .map(|(p, f)| (*p, *f))
        .filter(|(_, f)| is_unknown(f))
        .collect();
    let mut ledger = if unknown.is_empty() {
        Ledger::new()
    } else {
        read(&unknown)
    };
    for record in known(files) {
        assert!(ledger.insert(record));
    }
    ledger
}

/// Everything that a ledger says.
fn state(ledger: &Ledger) -> (Vec<Pair>, Vec<SessionState>, usize) {
    (ledger.pairs(), ledger.sessions(), ledger.unknown_format())
}

// REQ-LEDGER-003, REQ-NFR-007
#[test]
fn a_ledger_survives_files_and_read() {
    check(CASES, MAX_SIZE, files, |files| {
        let ledger = read(files);
        let written: Vec<(&str, &[u8])> = ledger.files().collect();
        let mut expected: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(path, file)| (*path, &*file.bytes))
            .collect();
        expected.push(("format", LEDGER_FORMAT));
        expected.sort();
        let again = Ledger::read(written.iter().map(|(path, bytes)| leaf(path, bytes)));
        written == expected
            && ledger.len() == files.len()
            && ledger == build(files)
            && again == Ok(ledger.clone())
    });
}

// REQ-LEDGER-001, REQ-LEDGER-002
#[test]
fn merge_is_commutative_associative_and_idempotent() {
    let three = |rng: &mut Rng, size: usize| [(); 3].map(|()| files(rng, size));
    check(CASES, MAX_SIZE, three, |parts| {
        let [a, b, c] = [&parts[0], &parts[1], &parts[2]].map(build);
        let ab = a.merge(&b).unwrap();
        let all = ab.merge(&c).unwrap();
        let union: Files = parts.iter().flatten().map(|(p, f)| (*p, *f)).collect();
        all == build(&union)
            && b.merge(&a).as_ref() == Ok(&ab)
            && a.merge(&b.merge(&c).unwrap()).as_ref() == Ok(&all)
            && a.merge(&a).as_ref() == Ok(&a)
            && all.merge(&b).as_ref() == Ok(&all)
            && [&a, &b, &c, &ab]
                .iter()
                .all(|part| all.extends(part) == Ok(()))
    });
}

// REQ-LEDGER-001
#[test]
fn a_ledger_extends_another_exactly_when_it_has_all_of_its_records() {
    let two = |rng: &mut Rng, size: usize| {
        let parent = files(rng, size);
        let mut child = files(rng, size);
        // Most of the parent, and often all of it.
        let kept = parent.iter().filter(|_| rng.below(12) > 0);
        child.extend(kept);
        (parent, child)
    };
    check(CASES, MAX_SIZE, two, |(parent, child)| {
        let missing = parent.keys().find(|path| !child.contains_key(*path));
        build(child).extends(&build(parent)) == missing.map_or(Ok(()), |path| Err(path.to_string()))
    });
}

// REQ-LEDGER-002, REQ-LINK-009, REQ-CAPTURE-005
#[test]
fn how_records_are_split_into_ledgers_makes_no_difference() {
    let split = |rng: &mut Rng, size: usize| {
        let all = files(rng, size);
        let mut parts = vec![Files::new(); 1 + rng.below(4)];
        for (&path, &file) in &all {
            let first = rng.below(parts.len());
            parts[first].insert(path, file);
            // Some records are in two parts.
            if rng.below(3) == 0 {
                let second = rng.below(parts.len());
                parts[second].insert(path, file);
            }
        }
        (all, parts)
    };
    check(CASES, MAX_SIZE, split, |(all, parts)| {
        let merged = parts.iter().fold(Ledger::new(), |merged, part| {
            build(part).merge(&merged).unwrap()
        });
        state(&merged) == state(&build(all))
    });
}

// What FORMATS sections 3.1 to 3.4 say, written a second time in another way.

fn known(files: &Files) -> Vec<Record> {
    files
        .values()
        .filter_map(|file| file.record.clone())
        .collect()
}

/// True when `link` is right for the observations that count, and there is at least one.
fn is_union(link: &LogicalLink, counting: &[&Link]) -> bool {
    let mine: Vec<_> = counting
        .iter()
        .filter(|one| one.kind() == link.kind() && one.origin() == link.origin())
        .collect();
    let tags: BTreeSet<String> = mine
        .iter()
        .flat_map(|one| one.evidence().iter().map(Evidence::tag))
        .collect();
    let shown: Vec<String> = link.evidence().iter().map(Evidence::tag).collect();
    link.records() == mine.len()
        && shown == tags.into_iter().collect::<Vec<_>>()
        && mine.iter().any(|one| one.at() == link.at())
        && mine.iter().all(|one| one.at() >= link.at())
}

fn is_right_pair(pair: &Pair, commit: &str, session: &str, records: &[Record]) -> bool {
    let is_mine = |c: &CommitId, s: &SessionKey| c.as_str() == commit && s.as_str() == session;
    let mut links = Vec::new();
    let mut voids = Vec::new();
    for record in records {
        match record.body() {
            Body::Link(link) if is_mine(link.commit(), link.session()) => links.push(link),
            Body::Void(void) if is_mine(void.commit(), void.session()) => voids.push(record.id()),
            _ => {}
        }
    }
    let is_open = |id: &&&RecordId| !links.iter().any(|link| link.after().contains(id));
    let mut open: Vec<_> = voids
        .iter()
        .filter(is_open)
        .map(|id| (*id).clone())
        .collect();
    open.sort();
    let counting: Vec<&Link> = match (voids.len(), open.len()) {
        (0, _) => links,
        (_, 0) => {
            links.retain(|link| link.kind() == LinkKind::Manual);
            links
        }
        _ => vec![],
    };
    let order = ["agent", "assisted", "rewritten", "derived", "manual"];
    let place = |link: &LogicalLink| {
        let kind = order.iter().position(|kind| *kind == link.kind().as_str());
        (kind, link.origin().map_or("", CommitId::as_str).to_string())
    };
    let shown: usize = pair.links().iter().map(LogicalLink::records).sum();
    (pair.commit().as_str(), pair.session().as_str()) == (commit, session)
        && pair.withdrawn() != open.is_empty()
        && pair.open_voids() == open
        && pair.voids() == voids.len()
        && shown == counting.len()
        && pair.links().iter().all(|link| is_union(link, &counting))
        && pair.links().is_sorted_by(|a, b| place(a) < place(b))
}

// REQ-LINK-004, REQ-LINK-009, REQ-NFR-007
#[test]
fn a_pair_is_what_its_records_say() {
    check(CASES, MAX_SIZE, files, |files| {
        let ledger = build(files);
        let records = known(files);
        let mut listed = Vec::new();
        for of in COMMITS {
            let commit = CommitId::new(of).unwrap();
            let mut of_commit = Vec::new();
            for key in ["claude-code:b", "codex:a"] {
                let pair = ledger.pair(&commit, &SessionKey::new(key).unwrap());
                if !is_right_pair(&pair, of, key, &records) {
                    return false;
                }
                let has_record = records.iter().any(|record| match record.body() {
                    Body::Link(link) => {
                        link.commit() == pair.commit() && link.session() == pair.session()
                    }
                    Body::Void(void) => {
                        void.commit() == pair.commit() && void.session() == pair.session()
                    }
                    _ => false,
                });
                if has_record {
                    of_commit.push(pair);
                }
            }
            if ledger.pairs_of_commit(&commit) != of_commit {
                return false;
            }
            listed.extend(of_commit);
        }
        ledger.pairs() == listed
    });
}

fn is_right_session(found: &Option<SessionState>, key: &str, records: &[Record]) -> bool {
    let mut entries = Vec::new();
    let mut tombstones = Vec::new();
    for record in records {
        match record.body() {
            Body::Session(entry) if entry.body().session().as_str() == key => entries.push(entry),
            Body::Tombstone(stone) if stone.session().as_str() == key => tombstones.push(stone),
            _ => {}
        }
    }
    let Some(state) = found else {
        return entries.is_empty() && tombstones.is_empty();
    };
    let count = |id: &SnapshotId| entries.iter().filter(|e| e.snapshot() == id).count();
    let bytes = |id: &SnapshotId| match count(id) {
        1 => entries
            .iter()
            .find(|entry| entry.snapshot() == id)
            .map(|entry| entry.body().transcript().bytes()),
        _ => None,
    };
    // `a` is shown rather than `b`.
    let wins = |a: &SnapshotId, b: &SnapshotId| match (bytes(a), bytes(b)) {
        (Some(x), Some(y)) if x != y => x > y,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        _ => a <= b,
    };
    let is_removed = |id: &SnapshotId| {
        let removes = |stone: &&Tombstone| stone.snapshot().is_none_or(|named| named == id);
        tombstones.iter().any(removes) || entries.iter().any(|e| e.body().replaces().contains(id))
    };
    let ids: BTreeSet<SnapshotId> = entries.iter().map(|e| e.snapshot().clone()).collect();
    let current: Vec<_> = ids.iter().filter(|id| !is_removed(id)).cloned().collect();
    let conflicts: Vec<_> = ids.iter().filter(|id| count(id) > 1).cloned().collect();
    let scrubbed: BTreeSet<_> = tombstones.iter().filter_map(|t| t.snapshot()).collect();
    state.session().as_str() == key
        && state.purged() == tombstones.iter().any(|stone| stone.snapshot().is_none())
        && state.scrubbed().iter().collect::<Vec<_>>() == scrubbed.into_iter().collect::<Vec<_>>()
        && state.current() == current
        && state.conflicts() == conflicts
        && state.diverged() == (current.len() >= 2)
        && match state.shown() {
            Some(shown) => current.contains(shown) && current.iter().all(|id| wins(shown, id)),
            None => current.is_empty(),
        }
        && ids.iter().all(|id| {
            // `records` is sorted by path, which for the entries of one session is by record ID.
            let of_id = entries.iter().filter(|entry| entry.snapshot() == id);
            of_id.copied().eq(state.entries(id))
        })
}

// REQ-CAPTURE-005, REQ-NFR-007
#[test]
fn a_session_is_what_its_records_say() {
    check(CASES, MAX_SIZE, files, |files| {
        let ledger = build(files);
        let records = known(files);
        let mut keys = SESSIONS.map(|key| SessionKey::new(key).unwrap());
        keys.sort_by(|a, b| a.id().cmp(b.id()));
        let found = keys.each_ref().map(|key| ledger.session(key));
        let are_right = keys
            .iter()
            .zip(&found)
            .all(|(key, state)| is_right_session(state, key.as_str(), &records));
        are_right && ledger.sessions() == found.into_iter().flatten().collect::<Vec<_>>()
    });
}

// REQ-CAPTURE-005
#[test]
fn a_record_makes_no_other_snapshot_current_than_its_own() {
    let one_more = |rng: &mut Rng, size: usize| (files(rng, size), record(rng));
    check(CASES, MAX_SIZE, one_more, |(files, added)| {
        let mut ledger = build(files);
        let current = |ledger: &Ledger| -> BTreeSet<(String, SnapshotId)> {
            let sessions = ledger.sessions();
            let ids = sessions.iter().flat_map(|state| {
                let key = state.session().as_str().to_string();
                state
                    .current()
                    .iter()
                    .map(move |id| (key.clone(), id.clone()))
            });
            ids.collect()
        };
        let before = current(&ledger);
        ledger.insert(added.clone());
        let own = match added.body() {
            Body::Session(entry) => Some((
                entry.body().session().as_str().to_string(),
                entry.snapshot().clone(),
            )),
            _ => None,
        };
        let after = current(&ledger);
        after.difference(&before).all(|id| Some(id) == own.as_ref())
    });
}

/// A ledger, a pair and the times of three commands.
type Commands = (Files, CommitId, SessionKey, [Time; 3]);

/// The pairs of files that are a void at the latest time and a manual link that answers it.
fn answered_at_the_end() -> &'static [[(&'static str, &'static File); 2]] {
    static FOUND: OnceLock<Vec<[(&str, &File); 2]>> = OnceLock::new();
    FOUND.get_or_init(|| {
        let mut voids = BTreeMap::new();
        for (path, file) in pool() {
            let Some(record) = &file.record else { continue };
            if matches!(record.body(), Body::Void(void) if void.at().seconds() == MAX_TIME) {
                voids.insert(record.id(), (path.as_str(), file));
            }
        }
        let answers = pool().iter().filter_map(|(path, file)| {
            let Body::Link(link) = file.record.as_ref()?.body() else {
                return None;
            };
            let void = link.after().iter().find_map(|id| voids.get(id))?;
            Some([*void, (path.as_str(), file)])
        });
        answers.collect()
    })
}

fn commands(rng: &mut Rng, size: usize) -> Commands {
    let times = [time(rng), time(rng), time(rng)];
    let mut files = files(rng, size);
    if rng.below(8) == 0 {
        files.extend(*rng.pick(answered_at_the_end()));
    }
    // Mostly a pair that has a manual link.
    let manual = known(&files)
        .into_iter()
        .find_map(|record| match record.body() {
            Body::Link(link) if link.kind() == LinkKind::Manual => {
                Some((link.commit().clone(), link.session().clone()))
            }
            _ => None,
        });
    let (commit, session) = manual.unwrap_or_else(|| (commit(rng), session(rng)));
    (files, commit, session, times)
}

// REQ-LINK-009, REQ-LEDGER-001
#[test]
fn a_person_can_link_and_unlink_any_number_of_times() {
    check(CASES, MAX_SIZE, commands, |(files, of, key, times)| {
        let start = build(files);
        let mut ledger = start.clone();
        times.iter().all(|&now| {
            let links = ledger.plan_link(of, key, now).unwrap();
            let all_new = links.into_iter().all(|record| ledger.insert(record));
            let linked = ledger.pair(of, key);
            let kinds: Vec<LinkKind> = linked.links().iter().map(LogicalLink::kind).collect();
            let is_linked = !linked.withdrawn() && kinds.contains(&LinkKind::Manual);
            let again = times
                .iter()
                .all(|&at| ledger.plan_link(of, key, at) == Ok(vec![]));

            let void = ledger.plan_unlink(of, key, now).unwrap().unwrap();
            let is_new = ledger.insert(void);
            let unlinked = ledger.pair(of, key);
            let is_withdrawn = unlinked.withdrawn() && unlinked.links().is_empty();
            let nothing = times
                .iter()
                .all(|&at| ledger.plan_unlink(of, key, at) == Ok(None));
            all_new && is_linked && again && is_new && is_withdrawn && nothing
        }) && ledger.extends(&start) == Ok(())
    });
}

/// The first void of the pair from `now` on that no manual link of the pair in `files` names.
fn first_unnamed(files: &Files, of: &CommitId, key: &SessionKey, now: Time) -> Record {
    let records = known(files);
    let is_named = |void: &Record| {
        records.iter().any(|record| match record.body() {
            Body::Link(link) => {
                (link.commit(), link.session()) == (of, key) && link.after().contains(void.id())
            }
            _ => false,
        })
    };
    (now.seconds()..)
        .map(|second| void(of, key, Time::new(second).unwrap()))
        .find(|void| !is_named(void))
        .unwrap()
}

// REQ-LINK-009
#[test]
fn an_unlink_withdraws_a_pair_in_any_state() {
    // The times of the commands are far from the latest one, so there is always a time left.
    check(CASES, MAX_SIZE, commands, |(files, of, key, [now, ..])| {
        let mut ledger = build(files);
        let is_withdrawn = ledger.pair(of, key).withdrawn();
        match ledger.plan_unlink(of, key, *now) {
            Ok(None) => is_withdrawn,
            Ok(Some(void)) => {
                !is_withdrawn
                    && void == first_unnamed(files, of, key, *now)
                    && ledger.insert(void)
                    && ledger.pair(of, key).withdrawn()
            }
            Err(_) => false,
        }
    });
}

// REQ-LINK-009
#[test]
fn the_generated_ledgers_reach_the_hard_cases_of_unlink() {
    let (mut named_in_advance, mut answered_at_the_end) = (0, 0);
    let latest = Time::new(MAX_TIME).unwrap();
    for seed in 0..CASES {
        let size = 1 + seed as usize % MAX_SIZE;
        let (files, of, key, [now, ..]) = commands(&mut Rng::new(seed), size);
        let ledger = build(&files);
        let Some(planned) = ledger.plan_unlink(&of, &key, now).unwrap() else {
            continue;
        };
        let at_now = void(&of, &key, now);
        let is_unwritten = ledger.get(at_now.path()).is_none();
        named_in_advance += usize::from(planned != at_now && is_unwritten);
        let at_the_end = void(&of, &key, latest);
        answered_at_the_end += usize::from(ledger.get(at_the_end.path()).is_some());
    }
    assert!(named_in_advance > 500, "only {named_in_advance}");
    assert!(answered_at_the_end > 100, "only {answered_at_the_end}");
}

// REQ-LINK-004, REQ-LINK-009
#[test]
fn an_observation_is_written_once_and_never_on_a_pair_with_a_void() {
    let observed = |rng: &mut Rng, size: usize| (files(rng, size), observation(rng));
    check(CASES, MAX_SIZE, observed, |(files, link)| {
        let mut ledger = build(files);
        let before = ledger.pair(link.commit(), link.session());
        let same = |old: &Link| {
            old.commit() == link.commit()
                && old.session() == link.session()
                && old.kind() == link.kind()
                && old.origin() == link.origin()
        };
        let tags = |link: &Link| -> BTreeSet<String> {
            link.evidence().iter().map(Evidence::tag).collect()
        };
        let is_covered = known(files).iter().any(|record| match record.body() {
            Body::Link(old) => same(old) && tags(old).is_superset(&tags(link)),
            _ => false,
        });
        let expected = Record::new(Body::Link(link.clone())).unwrap();
        match ledger.plan_observation(link.clone()).unwrap() {
            None => before.voids() > 0 || is_covered,
            Some(record) => {
                before.voids() == 0
                    && !is_covered
                    && record == expected
                    && ledger.insert(record)
                    && ledger.plan_observation(link.clone()) == Ok(None)
            }
        }
    });
}

/// A file of any tree.
#[derive(Debug, Clone)]
struct AnyFile {
    path: String,
    mode: u32,
    bytes: Vec<u8>,
    is_loaded: bool,
}

impl AnyFile {
    fn leaf(&self) -> Leaf<'_> {
        let content = if self.is_loaded {
            Content::Bytes(&self.bytes)
        } else {
            Content::Measured {
                bytes: self.bytes.len() as u64,
                sha256: "",
            }
        };
        Leaf {
            path: &self.path,
            mode: self.mode,
            content,
        }
    }
}

/// A valid tree with up to three changes, and its files in any order.
fn any_tree(rng: &mut Rng, size: usize) -> Vec<AnyFile> {
    let file = |(path, bytes): (&str, &[u8])| AnyFile {
        path: path.to_string(),
        mode: MODE_FILE,
        bytes: bytes.to_vec(),
        is_loaded: true,
    };
    let records = files(rng, size);
    let records = records.iter().map(|(path, file)| (*path, &*file.bytes));
    let all = records.chain([("format", LEDGER_FORMAT)]);
    let mut tree: Vec<AnyFile> = all.map(file).collect();
    for _ in 0..rng.below(4) {
        let at = rng.below(tree.len());
        let other = tree[rng.below(tree.len())].clone();
        let file = &mut tree[at];
        match rng.below(10) {
            0 => file.mode = *rng.pick(&[0o100755, 0o120000, 0o040000, 0o160000, 0]),
            1 => file.is_loaded = false,
            2 => file.bytes = vec![b' '; MAX_CANONICAL_BYTES + rng.below(2)],
            3 => file.bytes = other.bytes,
            4 => file.path = other.path,
            5 => file
                .path
                .push_str(rng.pick(&["/x", "0", "/", "\0", "\u{e9}"])),
            6 => {
                let class = rng.pick(&[
                    "links", "voids", "sessions", "note", "format", "A", "", "\u{e9}",
                ]);
                file.path = match file.path.split_once('/') {
                    Some((_, rest)) => format!("{class}/{rest}"),
                    None => class.to_string(),
                };
            }
            7 => {
                let place = rng.below(file.bytes.len() + 1);
                file.bytes.insert(place, rng.below(256) as u8);
            }
            8 => tree.push(other),
            _ => drop(tree.remove(at)),
        }
        if tree.is_empty() {
            break;
        }
    }
    for at in 1..tree.len() {
        tree.swap(at, rng.below(at + 1));
    }
    tree
}

fn read_any<'a>(files: impl IntoIterator<Item = &'a AnyFile>) -> Result<Ledger, TreeError> {
    Ledger::read(files.into_iter().map(AnyFile::leaf))
}

// REQ-NFR-008, REQ-LEDGER-003
#[test]
fn any_tree_is_read_whole_or_refused_at_its_first_problem() {
    check(CASES, MAX_SIZE, any_tree, |tree| {
        let result = read_any(tree);
        if read_any(tree.iter().rev()) != result {
            return false;
        }
        let TreeError { path, problem } = match result {
            Ok(ledger) => {
                let mut sorted: Vec<&AnyFile> = tree.iter().collect();
                sorted.sort_by(|a, b| a.path.cmp(&b.path));
                let files = sorted.iter().map(|file| (&*file.path, &*file.bytes));
                // Git can store it: no file is where a directory is.
                let is_directory = |f: &AnyFile| {
                    let inside = format!("{}/", f.path);
                    tree.iter().any(|other| other.path.starts_with(&inside))
                };
                return tree.iter().all(|f| f.is_loaded && f.mode == MODE_FILE)
                    && !tree.iter().any(is_directory)
                    && ledger.files().eq(files);
            }
            Err(error) => error,
        };
        let format = AnyFile {
            path: "format".to_string(),
            mode: MODE_FILE,
            bytes: LEDGER_FORMAT.to_vec(),
            is_loaded: true,
        };
        // Everything before the path is right, given a format.
        let before = tree.iter().filter(|f| f.path < path && f.path != "format");
        if read_any(before.chain([&format])).is_err() {
            return false;
        }
        let there: Vec<&AnyFile> = tree.iter().filter(|file| file.path == path).collect();
        let has_format = tree.iter().any(|file| file.path == "format");
        match (&*there, &problem) {
            ([], TreeProblem::NoFormat) => path == "format" && !has_format,
            ([], _) | (_, TreeProblem::NoFormat) => false,
            ([one], _) => {
                // The file is refused for the same reason in a tree of its own.
                let own_format = (path != "format").then_some(&format);
                let alone = read_any([*one].into_iter().chain(own_format));
                (path.as_str() <= "format" || has_format)
                    && alone == Err(TreeError { path, problem })
            }
            _ => problem == TreeProblem::Repeated,
        }
    });
}
