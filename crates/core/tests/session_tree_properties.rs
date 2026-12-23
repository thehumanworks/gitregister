//! Properties of `register_core::session_tree` over generated trees and ledgers.
//!
//! A family is one session with a few snapshots that replace one another, and the records that a ledger can have
//! about them, false ones too. A case takes a family and picks which snapshots a tree has and which records a
//! ledger has, as bit sets.

mod support;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{
    Body, Manifest, Provider, Record, RecordError, Scope, SessionBody, SessionEntry, SessionParts,
    Stats, StatsParts, Tombstone, TranscriptInfo,
};
use register_core::session_tree::{Judged, SessionTree, SessionTreeError, SessionTreeProblem};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{
    LEDGER_FORMAT, LedgerPath, SESSION_FORMAT, SessionPath, ledger_path, parse_session_path,
};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const CASES: u64 = 10_000;
/// How many families there are to choose from. They are made once, which takes much of the time.
const FAMILIES: u64 = 120;

const SNAPSHOTS: usize = 5;
const SESSION: &str = "codex:a";
const OTHER_SESSION: &str = "claude-code:b";

/// Snapshots or records of a family, one bit for each.
type Set = u32;

fn has(set: Set, index: usize) -> bool {
    set >> index & 1 == 1
}

/// What a record says about the snapshots of the session, by their number.
#[derive(Debug, Clone, PartialEq)]
enum Fact {
    /// An entry. It is false when it is not what the manifest says.
    Entry {
        of: usize,
        replaces: Vec<usize>,
        is_true: bool,
    },
    Scrub(usize),
    Purge,
    /// Of another session, or of unknown format.
    Nothing,
}

struct Fork {
    manifest: Manifest,
    transcript: Vec<u8>,
}

struct Family {
    snapshots: Vec<Fork>,
    records: Vec<(Fact, String, Vec<u8>, Option<Record>)>,
    /// The tree with each set of the snapshots.
    trees: Vec<SessionTree>,
    /// The files of all snapshots, and those of a tree of another session.
    spare: Vec<File>,
}

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn body(session: &str, ended: u64, replaces: Vec<SnapshotId>, transcript: &[u8]) -> SessionBody {
    let session = key(session);
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let info = TranscriptInfo::new(transcript.len() as u64, "x", &hex_digest(transcript));
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        parent: None,
        started: None,
        ended: Time::new(ended).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: info.unwrap(),
        replaces,
        scope: Scope::Repo,
    });
    body.unwrap()
}

/// Some of the numbers below `end`, seldom many.
fn some(rng: &mut Rng, end: usize) -> Vec<usize> {
    (0..end).filter(|_| rng.below(3) == 0).collect()
}

fn family(seed: u64) -> Family {
    let rng = &mut Rng::new(seed);
    let mut snapshots: Vec<Fork> = Vec::new();
    let mut facts = Vec::new();
    let mut add = |fact, body| {
        let record = Record::new(body).unwrap();
        let (path, bytes) = (record.path().to_string(), record.encode().to_vec());
        facts.push((fact, path, bytes, Some(record)));
    };
    for of in 0..SNAPSHOTS {
        let replaces = some(rng, of);
        let ids = replaces.iter().map(|old| snapshots[*old].id().clone());
        let transcript = vec![of as u8; rng.below(3)];
        let ended = 10 * rng.below(4) as u64 + of as u64;
        let body = body(SESSION, ended, ids.collect(), &transcript);
        let manifest = Manifest::new(body, None).unwrap();
        let fact = Fact::Entry {
            of,
            replaces,
            is_true: true,
        };
        add(fact, Body::Session(manifest.entry().clone()));
        snapshots.push(Fork {
            manifest,
            transcript,
        });
    }
    let ids: Vec<&SnapshotId> = snapshots.iter().map(Fork::id).collect();
    // Entries that nobody made honestly. They can replace later snapshots, and in circles.
    for number in 0..3 {
        let of = rng.below(SNAPSHOTS);
        let mut replaces = some(rng, SNAPSHOTS);
        replaces.retain(|old| *old != of);
        let old = replaces.iter().map(|old| ids[*old].clone()).collect();
        let entry = SessionEntry::new(ids[of].clone(), body(SESSION, 100 + number, old, b""));
        let fact = Fact::Entry {
            of,
            replaces,
            is_true: false,
        };
        add(fact, Body::Session(entry.unwrap()));
    }
    let at = Time::new(5).unwrap();
    for (of, id) in ids.iter().enumerate() {
        let tombstone = Tombstone::new(key(SESSION), Some((*id).clone()), at);
        add(Fact::Scrub(of), Body::Tombstone(tombstone));
    }
    let purge = Tombstone::new(key(SESSION), None, at);
    add(Fact::Purge, Body::Tombstone(purge));
    // The same snapshot IDs under another session.
    let other = body(OTHER_SESSION, 1, vec![ids[1].clone(), ids[2].clone()], b"");
    let other = SessionEntry::new(ids[0].clone(), other).unwrap();
    add(Fact::Nothing, Body::Session(other));
    let other = Tombstone::new(key(OTHER_SESSION), Some(ids[3].clone()), at);
    add(Fact::Nothing, Body::Tombstone(other));
    let other = Tombstone::new(key(OTHER_SESSION), None, at);
    add(Fact::Nothing, Body::Tombstone(other));
    let newer = format!(r#"{{"n":{seed},"session":"{SESSION}","t":"tombstone","v":2}}"#);
    let path = ledger_path(LedgerPath::Tombstone {
        session: key(SESSION).id().as_str(),
        record: &hex_digest(newer.as_bytes()),
    });
    facts.push((Fact::Nothing, path.unwrap(), newer.into_bytes(), None));

    let trees = (0..1 << SNAPSHOTS).map(|set| tree(&snapshots, set));
    let mut spare = files(&snapshots, (1 << SNAPSHOTS) - 1);
    spare.extend(files(&[other_fork()], 1));
    Family {
        trees: trees.collect(),
        spare,
        snapshots,
        records: facts,
    }
}

fn tree(snapshots: &[Fork], set: Set) -> SessionTree {
    let files = files(snapshots, set);
    let leaves = files.iter().map(File::leaf);
    SessionTree::read(&key(SESSION), leaves).unwrap()
}

impl Fork {
    fn id(&self) -> &SnapshotId {
        self.manifest.snapshot_id()
    }
}

impl Family {
    /// The family of a case.
    fn of(number: usize) -> &'static Family {
        static ALL: OnceLock<Vec<Family>> = OnceLock::new();
        &ALL.get_or_init(|| (0..FAMILIES).map(family).collect())[number]
    }

    fn tree(&self, set: Set) -> &SessionTree {
        &self.trees[set as usize]
    }

    fn ledger(&self, set: Set) -> Ledger {
        let chosen = self.records.iter().enumerate();
        let chosen: Vec<_> = chosen.filter(|(at, _)| has(set, *at)).collect();
        let unknown = chosen.iter().filter(|(_, (.., record))| record.is_none());
        let leaves = unknown.map(|(_, (_, path, bytes, _))| leaf(path, bytes));
        let mut ledger = Ledger::read(leaves.chain([leaf("format", LEDGER_FORMAT)])).unwrap();
        for record in chosen.iter().filter_map(|(_, (.., record))| record.clone()) {
            assert!(ledger.insert(record));
        }
        ledger
    }

    fn facts(&self, ledger: Set) -> impl Iterator<Item = &Fact> {
        let chosen = self.records.iter().enumerate();
        chosen
            .filter(move |(at, _)| has(ledger, *at))
            .map(|(_, (fact, ..))| fact)
    }

    /// The snapshots of a list that the product made, as a set.
    fn set<'a>(&self, ids: impl IntoIterator<Item = &'a SnapshotId>) -> Set {
        let number = |id| self.snapshots.iter().position(|one| one.id() == id);
        ids.into_iter().map(|id| 1 << number(id).unwrap()).sum()
    }

    /// The set that `merge` keeps, after a check of the order and of the flags.
    fn merge(&self, ours: Set, theirs: Set, ledger: &Ledger) -> Set {
        let kept = self.tree(ours).merge(self.tree(theirs), ledger);
        assert!(kept.is_sorted_by(|a, b| a.0 < b.0));
        for (id, from_theirs) in &kept {
            let is_ours = self.set([id]) & ours != 0;
            let is_theirs = self.set([id]) & theirs != 0;
            assert!(is_ours || is_theirs);
            assert_eq!(*from_theirs, !is_ours);
        }
        self.set(kept.iter().map(|(id, _)| id))
    }

    // What FORMATS sections 3.3, 3.4 and 4 say, written a second time over facts.

    /// The snapshots that are replaced, scrubbed or purged, whether or not they have an entry.
    fn removed(&self, ledger: Set) -> Set {
        let all = (1 << SNAPSHOTS) - 1;
        self.facts(ledger).fold(0, |removed, fact| {
            removed
                | match fact {
                    Fact::Entry { replaces, .. } => replaces.iter().map(|old| 1 << old).sum(),
                    Fact::Scrub(of) => 1 << of,
                    Fact::Purge => all,
                    Fact::Nothing => 0,
                }
        })
    }

    /// The snapshots that have an entry, or a true entry.
    fn with_entry(&self, ledger: Set, only_true: bool) -> Set {
        self.facts(ledger).fold(0, |found, fact| match fact {
            Fact::Entry { of, is_true, .. } if *is_true || !only_true => found | 1 << of,
            _ => found,
        })
    }

    fn current(&self, ledger: Set) -> Set {
        self.with_entry(ledger, false) & !self.removed(ledger)
    }

    fn used(&self, ledger: Set) -> Set {
        self.with_entry(ledger, true) & !self.removed(ledger)
    }
}

fn leaf<'a>(path: &'a str, bytes: &'a [u8]) -> Leaf<'a> {
    Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    }
}

/// A family with trees and ledgers of it.
#[derive(Debug)]
struct Case<const T: usize, const L: usize> {
    family: usize,
    trees: [Set; T],
    ledgers: [Set; L],
}

fn any_tree(rng: &mut Rng) -> Set {
    rng.below(1 << SNAPSHOTS) as Set
}

/// Most of the true entries and few of the rest, fewer for a smaller size.
fn any_ledger(rng: &mut Rng, family: &Family, size: usize) -> Set {
    let records = family.records.iter().enumerate();
    let chosen = records.filter(|(_, (fact, ..))| match fact {
        Fact::Entry { is_true: true, .. } => rng.below(8) < size,
        Fact::Purge => rng.below(200) < size,
        Fact::Nothing => rng.below(20) < size,
        _ => rng.below(80) < size,
    });
    chosen.map(|(at, _)| 1 << at).sum()
}

const MAX_SIZE: usize = 8;

fn case<const T: usize, const L: usize>(rng: &mut Rng, size: usize) -> Case<T, L> {
    let family = rng.below(FAMILIES as usize);
    Case {
        family,
        trees: [(); T].map(|()| any_tree(rng)),
        ledgers: [(); L].map(|()| any_ledger(rng, Family::of(family), size)),
    }
}

// REQ-CAPTURE-005, REQ-PRIV-002, REQ-LEDGER-003
#[test]
fn a_tree_is_judged_as_its_ledger_says() {
    check(CASES, MAX_SIZE, case::<1, 1>, |case| {
        let family = Family::of(case.family);
        let ([tree], [ledger]) = (case.trees, case.ledgers);
        let Judged {
            used,
            mismatched,
            ignored,
        } = family.tree(tree).judge(&family.ledger(ledger));
        let (current, right) = (family.current(ledger), family.used(ledger));
        [&used, &mismatched, &ignored]
            .iter()
            .all(|list| list.is_sorted_by(|a, b| a < b))
            && family.set(&used) == tree & right
            && family.set(&mismatched) == tree & current & !right
            && family.set(&ignored) == tree & !current
    });
}

// REQ-CAPTURE-005
#[test]
fn merge_is_commutative_associative_and_idempotent() {
    check(CASES, MAX_SIZE, case::<3, 1>, |case| {
        let family = Family::of(case.family);
        let ([a, b, c], [records]) = (case.trees, case.ledgers);
        let ledger = &family.ledger(records);
        let merge = |ours, theirs| family.merge(ours, theirs, ledger);
        let state = ledger.session(&key(SESSION));
        let current = state.map_or(0, |state| family.set(state.current()));
        let used = family.set(&family.tree(a).judge(ledger).used);
        let ab = merge(a, b);
        let all = merge(ab, c);
        // With the formula, which has no order, these stand for every order and grouping.
        ab == merge(b, a)
            && merge(a, a) == used
            && merge(used, used) == used
            && ab & !current == 0
            && all == (a | b | c) & family.used(records)
            && merge(a, merge(b, c)) == all
            && merge(merge(c, a), b) == all
    });
}

// REQ-CAPTURE-005, REQ-PRIV-002, REQ-NFR-008
#[test]
fn a_replaced_or_purged_snapshot_never_comes_back() {
    // Whatever trees anybody makes, and whatever records are added later.
    check(CASES, MAX_SIZE, case::<2, 2>, |case| {
        let family = Family::of(case.family);
        let ([ours, theirs], [before, more]) = (case.trees, case.ledgers);
        let ledger = family.ledger(before);
        let later = ledger.merge(&family.ledger(more)).unwrap();
        let removed = family.removed(before);
        family.merge(ours, theirs, &ledger) & removed == 0
            && family.merge(ours, theirs, &later) & removed == 0
            && family.set(&family.tree(theirs).judge(&later).used) & removed == 0
    });
}

// REQ-CAPTURE-005, REQ-PRIV-002
#[test]
fn a_new_record_adds_no_snapshot_but_the_one_it_describes() {
    let one_more = |rng: &mut Rng, size: usize| {
        let case = case::<2, 1>(rng, size);
        let added = rng.below(Family::of(case.family).records.len());
        (case, added)
    };
    check(CASES, MAX_SIZE, one_more, |(case, added)| {
        let family = Family::of(case.family);
        let ([ours, theirs], [records]) = (case.trees, case.ledgers);
        let kept = family.merge(ours, theirs, &family.ledger(records));
        let later = family.ledger(records | 1 << added);
        let gained = family.merge(ours, theirs, &later) & !kept;
        let own = match &family.records[*added].0 {
            Fact::Entry {
                of, is_true: true, ..
            } => 1 << of,
            _ => 0,
        };
        gained & !own == 0
    });
}

// REQ-CAPTURE-005, REQ-PRIV-002, REQ-STORE-002
#[test]
fn clones_that_sync_in_any_order_end_with_the_same_snapshots() {
    // Each clone starts with content that its own ledger describes, as a capture leaves it. A sync takes the
    // ledger of the remote first, and then merges the trees under both.
    let clones = |rng: &mut Rng, size: usize| {
        let case = case::<3, 3>(rng, size);
        let syncs: Vec<usize> = (0..rng.below(6)).map(|_| rng.below(3)).collect();
        (case, syncs)
    };
    check(CASES, MAX_SIZE, clones, |(case, syncs)| {
        let family = Family::of(case.family);
        let mut clones: Vec<(Set, Set)> = std::iter::zip(case.ledgers, case.trees)
            .map(|(ledger, tree)| (ledger, tree & family.used(ledger)))
            .collect();
        let ledger = case.ledgers.iter().fold(0, |all, one| all | one);
        let content = clones.iter().fold(0, |all, one| all | one.1);
        let mut remote: (Set, Set) = (0, 0);
        // At the end every clone syncs, and once more to see what the others brought.
        for &at in syncs.iter().chain(&[0, 1, 2, 0, 1, 2]) {
            let records = clones[at].0 | remote.0;
            let held = family.merge(clones[at].1, remote.1, &family.ledger(records));
            clones[at] = (records, held);
            remote = (records, held);
            if held & family.removed(records) != 0 {
                return false;
            }
        }
        let expected = (ledger, content & family.used(ledger));
        remote == expected && clones.iter().all(|clone| *clone == expected)
    });
}

#[test]
fn the_cases_have_what_the_properties_are_about() {
    let mut seen = [0; 6];
    for seed in 0..CASES {
        let size = 1 + seed as usize % MAX_SIZE;
        let case = case::<2, 1>(&mut Rng::new(seed), size);
        let family = Family::of(case.family);
        let ([ours, theirs], [ledger]) = (case.trees, case.ledgers);
        let kept = (ours | theirs) & family.used(ledger);
        let is_purged = family.facts(ledger).any(|fact| *fact == Fact::Purge);
        let mismatched = family.current(ledger) & !family.used(ledger);
        let conditions = [
            kept == 0,
            kept.count_ones() > 1,
            kept & !ours != 0 && kept & !theirs != 0,
            is_purged && ours != 0,
            mismatched & ours != 0,
            family.removed(ledger) & family.with_entry(ledger, true) & ours != 0 && !is_purged,
        ];
        for (count, is_met) in seen.iter_mut().zip(conditions) {
            *count += u32::from(is_met);
        }
    }
    assert!(seen.iter().all(|count| *count > 100), "{seen:?}");
}

// Trees as a remote can have them.

#[derive(Debug, Clone, PartialEq)]
enum Blob {
    Loaded(Vec<u8>),
    Measured(u64, String),
}

#[derive(Debug, Clone, PartialEq)]
struct File {
    path: String,
    mode: u32,
    blob: Blob,
}

impl File {
    fn new(path: &str, blob: Blob) -> File {
        File {
            path: path.to_string(),
            mode: MODE_FILE,
            blob,
        }
    }

    fn leaf(&self) -> Leaf<'_> {
        Leaf {
            path: &self.path,
            mode: self.mode,
            content: match &self.blob {
                Blob::Loaded(bytes) => Content::Bytes(bytes),
                Blob::Measured(bytes, sha256) => Content::Measured {
                    bytes: *bytes,
                    sha256,
                },
            },
        }
    }
}

fn path_of(snapshot: &str, file: &str) -> String {
    format!("snapshots/{snapshot}/{file}")
}

/// The files of a valid tree. The transcripts of odd length are measured.
fn files(snapshots: &[Fork], set: Set) -> Vec<File> {
    let mut files = vec![File::new("format", Blob::Loaded(SESSION_FORMAT.to_vec()))];
    for (_, one) in snapshots.iter().enumerate().filter(|(at, _)| has(set, *at)) {
        let id = one.id().as_str();
        let manifest = Blob::Loaded(one.manifest.encode().to_vec());
        files.push(File::new(&path_of(id, "manifest"), manifest));
        let transcript = if one.transcript.len() % 2 == 1 {
            Blob::Measured(one.transcript.len() as u64, hex_digest(&one.transcript))
        } else {
            Blob::Loaded(one.transcript.clone())
        };
        files.push(File::new(&path_of(id, "transcript"), transcript));
    }
    files
}

fn damage(rng: &mut Rng, files: &mut Vec<File>, spare: &[File]) {
    let from = rng.pick(spare).clone();
    if files.is_empty() {
        return files.push(from);
    }
    let at = rng.below(files.len());
    let path = files[at].path.clone();
    let loaded = |bytes: &[u8]| Blob::Loaded(bytes.to_vec());
    match rng.below(12) {
        0 | 1 => drop(files.remove(at)),
        2 => files.push(from),
        3 => files.push(File { path, ..from }),
        4 => files[at].blob = from.blob,
        5 => files[at].mode = *rng.pick(&[0, 0o040_000, 0o100_755, 0o120_000, 0o160_000]),
        6 => files[at].path = from.path,
        7 => {
            let ends = ["", "/", "/x", "\n", "é"];
            files[at].path.push_str(rng.pick(&ends));
        }
        8 => {
            let texts = [
                "",
                "gitregister-session 2\n",
                "gitregister-session 01\n",
                r#"{"t":"snapshot","v":2}"#,
                r#"{"t":"snapshot","v":1}"#,
                r#"{"t":"session","v":2}"#,
            ];
            files[at].blob = loaded(rng.pick(&texts).as_bytes());
        }
        9 => files[at].blob = Blob::Measured(rng.below(3) as u64, hex_digest(b"")),
        10 => files[at].path = rng.pick(&["", "a", "snapshots", "snapshots/x"]).to_string(),
        _ => {
            if let Blob::Loaded(bytes) = &mut files[at].blob
                && !bytes.is_empty()
            {
                let byte = rng.below(bytes.len());
                bytes[byte] ^= 1 << rng.below(8);
            }
        }
    }
}

fn is_newer(file: &File) -> bool {
    let Blob::Loaded(bytes) = &file.blob else {
        return false;
    };
    if file.path == "format" {
        // The only numbers above 1 that `damage` can make have one or two digits.
        let numbers = 2..100;
        return numbers
            .map(|n| format!("gitregister-session {n}\n"))
            .any(|text| text.as_bytes() == bytes);
    }
    matches!(
        parse_session_path(&file.path),
        Some(SessionPath::Manifest { .. })
    ) && Manifest::parse(bytes) == Err(RecordError::NewerVersion)
}

/// What is wrong at one path, looked at by itself, when nothing is wrong at the paths before it.
fn problem_at(path: &str, files: &[File]) -> Option<SessionTreeProblem> {
    let mut here = files.iter().filter(|file| file.path == path);
    let file = here.next();
    let place = parse_session_path(path);
    let Some(file) = file else {
        return Some(match place {
            None => SessionTreeProblem::NoFormat,
            Some(SessionPath::Manifest { .. }) => SessionTreeProblem::NoManifest,
            Some(SessionPath::Transcript { .. }) => SessionTreeProblem::NoTranscript,
        });
    };
    if here.next().is_some() {
        return Some(SessionTreeProblem::Repeated);
    }
    if file.mode != MODE_FILE {
        return Some(SessionTreeProblem::Mode);
    }
    match place {
        None if path != "format" => Some(SessionTreeProblem::Shape),
        None => match &file.blob {
            Blob::Measured(..) => Some(SessionTreeProblem::TooLarge),
            Blob::Loaded(bytes) => {
                (bytes != SESSION_FORMAT).then_some(SessionTreeProblem::BadFormat)
            }
        },
        Some(SessionPath::Manifest { snapshot }) => {
            let bytes = match &file.blob {
                Blob::Loaded(bytes) if bytes.len() <= MAX_CANONICAL_BYTES => bytes,
                _ => return Some(SessionTreeProblem::TooLarge),
            };
            match Manifest::parse(bytes) {
                Err(error) => Some(SessionTreeProblem::Manifest(error)),
                Ok(_) if hex_digest(bytes) != snapshot => Some(SessionTreeProblem::NotItsId),
                Ok(manifest) => (manifest.body().session().as_str() != SESSION)
                    .then_some(SessionTreeProblem::OtherSession),
            }
        }
        Some(SessionPath::Transcript { snapshot }) => {
            let beside = path_of(snapshot, "manifest");
            let manifest = files.iter().find(|file| file.path == beside).unwrap();
            let Blob::Loaded(manifest) = &manifest.blob else {
                panic!("a manifest that is not loaded is a problem before this one");
            };
            let manifest = Manifest::parse(manifest).unwrap();
            let (size, hash) = match &file.blob {
                Blob::Loaded(bytes) => (bytes.len() as u64, hex_digest(bytes)),
                Blob::Measured(size, hash) => (*size, hash.clone()),
            };
            let stated = manifest.body().transcript();
            if size != stated.bytes() {
                Some(SessionTreeProblem::Size)
            } else {
                (hash != stated.sha256()).then_some(SessionTreeProblem::Hash)
            }
        }
    }
}

/// The refusal that the rules ask for, if they ask for one.
fn refusal(files: &[File]) -> Option<SessionTreeError> {
    let newer = files.iter().filter(|file| is_newer(file));
    if let Some(path) = newer.map(|file| file.path.clone()).min() {
        let problem = SessionTreeProblem::Newer;
        return Some(SessionTreeError { path, problem });
    }
    let mut paths = BTreeSet::from(["format".to_string()]);
    for file in files {
        paths.insert(file.path.clone());
        if let Some(SessionPath::Manifest { snapshot } | SessionPath::Transcript { snapshot }) =
            parse_session_path(&file.path)
        {
            paths.insert(path_of(snapshot, "manifest"));
            paths.insert(path_of(snapshot, "transcript"));
        }
    }
    paths.into_iter().find_map(|path| {
        let problem = problem_at(&path, files)?;
        Some(SessionTreeError { path, problem })
    })
}

/// A snapshot of another session.
fn other_fork() -> Fork {
    let body = body(OTHER_SESSION, 1, vec![], b"");
    Fork {
        manifest: Manifest::new(body, None).unwrap(),
        transcript: vec![],
    }
}

/// A valid tree with up to three changes.
fn damaged(rng: &mut Rng, size: usize) -> Vec<File> {
    let family = Family::of(rng.below(FAMILIES as usize));
    // Few snapshots, so that changes meet.
    let mut files = files(&family.snapshots, any_tree(rng) & any_tree(rng));
    for _ in 0..rng.below(4).min(size) {
        damage(rng, &mut files, &family.spare);
    }
    files
}

// REQ-NFR-008, REQ-LEDGER-003, REQ-NFR-007
#[test]
fn any_tree_is_read_whole_or_refused_at_its_first_problem() {
    check(CASES, MAX_SIZE, damaged, |files| {
        let read = SessionTree::read(&key(SESSION), files.iter().map(File::leaf));
        let reversed = SessionTree::read(&key(SESSION), files.iter().rev().map(File::leaf));
        let is_right = match (&read, refusal(files)) {
            (Err(error), Some(expected)) => *error == expected,
            (Ok(tree), None) => {
                let held = tree.snapshots().iter().all(|id| {
                    let path = path_of(id.as_str(), "manifest");
                    let bytes = tree.manifest(id).unwrap().encode().to_vec();
                    files.contains(&File::new(&path, Blob::Loaded(bytes)))
                });
                held && files.len() == 1 + 2 * tree.snapshots().len()
            }
            _ => false,
        };
        is_right && read == reversed
    });
}

// REQ-STORE-002
#[test]
fn a_commit_is_made_at_the_latest_end_of_its_snapshots() {
    let tree_id = "a".repeat(40);
    for family in (0..FAMILIES as usize).map(Family::of) {
        for set in 1..1 << SNAPSHOTS {
            let chosen = family.snapshots.iter().enumerate();
            let ends = chosen
                .filter(|(at, _)| has(set, *at))
                .map(|(_, one)| one.manifest.body().ended().seconds());
            let time = format!(" {} +0000\n", ends.max().unwrap());
            let commit = family.tree(set).commit(&tree_id).unwrap();
            let commit = String::from_utf8(commit).unwrap();
            assert_eq!(commit.matches(&time).count(), 2, "{commit}");
        }
    }
}
