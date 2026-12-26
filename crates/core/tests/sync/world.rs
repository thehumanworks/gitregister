//! Small ledgers, a remote beside them, and what is expected to be selected.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_core::sync::commits::Standing;
use register_core::sync::{
    Input, Item, Level, Push, Selection, SessionPush, Snapshots, State, States, Tree, Trees, Visit,
    Why, after, select, session_push, sessions_to_visit,
};
use register_kernel::names::{LEDGER_FORMAT, LedgerPath, ledger_path};
use register_kernel::sha256::hex_digest;

/// A session, one that it started, and one that this one started.
pub const ROOT: &str = "claude-code:root";
pub const SUB: &str = "claude-code:sub";
pub const DEEP: &str = "claude-code:deep";
/// A session of its own.
pub const OTHER: &str = "codex:other";

pub fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

pub fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

/// The commit whose ID repeats `digit`: 64 times for every other digit, as in a repository with SHA-256, and 40 times for
/// the rest.
pub fn commit(digit: char) -> CommitId {
    let digits = match digit {
        'b' | 'd' | 'f' | '1' => 64,
        _ => 40,
    };
    CommitId::new(&digit.to_string().repeat(digits)).unwrap()
}

/// A snapshot ID. A smaller number has a smaller ID.
pub fn snapshot(number: usize) -> SnapshotId {
    SnapshotId::new(&format!("{number:064x}")).unwrap()
}

pub fn ids(numbers: &[usize]) -> BTreeSet<SnapshotId> {
    numbers.iter().map(|number| snapshot(*number)).collect()
}

/// The entry of a snapshot: 100 bytes and 1 redaction for each unit of its number, if nothing else is said.
#[derive(Debug, Clone)]
pub struct Entry {
    pub session: &'static str,
    pub number: usize,
    pub bytes: u64,
    pub replaces: Vec<usize>,
    pub scope: Scope,
    pub parent: Option<&'static str>,
}

impl Entry {
    pub fn new(session: &'static str, number: usize) -> Entry {
        Entry {
            session,
            number,
            bytes: 100 * number as u64,
            replaces: vec![],
            scope: Scope::Repo,
            parent: None,
        }
    }

    pub fn mixed(mut self) -> Entry {
        self.scope = Scope::Mixed;
        self
    }

    pub fn under(mut self, parent: &'static str) -> Entry {
        self.parent = Some(parent);
        self
    }

    pub fn replacing(mut self, number: usize) -> Entry {
        self.replaces.push(number);
        self
    }

    pub fn record(&self) -> Record {
        let session = key(self.session);
        let counts = StatsParts {
            prompts: 0,
            responses: 0,
            tools: 0,
            redactions: self.number as u64,
            tokens: None,
        };
        let body = SessionBody::new(SessionParts {
            provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
            session,
            parent: self.parent.map(key),
            started: None,
            ended: time(1),
            stats: Stats::new(counts).unwrap(),
            transcript: TranscriptInfo::new(self.bytes, "x", &hex_digest(b"")).unwrap(),
            replaces: self
                .replaces
                .iter()
                .map(|number| snapshot(*number))
                .collect(),
            scope: self.scope,
        });
        let entry = SessionEntry::new(snapshot(self.number), body.unwrap()).unwrap();
        Record::new(Body::Session(entry)).unwrap()
    }
}

pub fn entry(session: &'static str, number: usize) -> Record {
    Entry::new(session, number).record()
}

pub fn link(digit: char, session: &str) -> Record {
    let evidence = vec![Evidence::ToolCommit];
    let (of, session) = (commit(digit), key(session));
    let link = Link::new(
        of,
        session,
        LinkKind::Agent,
        evidence,
        None,
        vec![],
        time(1),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// The link of a person that answers nothing.
pub fn by_hand(digit: char, session: &str) -> Record {
    let (of, session) = (commit(digit), key(session));
    let link = Link::new(of, session, LinkKind::Manual, vec![], None, vec![], time(1));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// The link of a person that answers `void`.
pub fn manual(digit: char, session: &str, void: &Record) -> Record {
    let (of, session) = (commit(digit), key(session));
    let after = vec![void.id().clone()];
    let link = Link::new(of, session, LinkKind::Manual, vec![], None, after, time(3));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

pub fn void(digit: char, session: &str) -> Record {
    let void = Void::new(commit(digit), key(session), time(2));
    Record::new(Body::Void(void)).unwrap()
}

pub fn purge(session: &str) -> Record {
    let tombstone = Tombstone::new(key(session), None, time(2));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

pub fn scrub(session: &str, number: usize) -> Record {
    let tombstone = Tombstone::new(key(session), Some(snapshot(number)), time(2));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

/// A record of a newer version: its path and its bytes.
pub type Newer = (String, Vec<u8>);

/// A session entry of a newer version.
pub fn newer_entry(session: &str) -> Newer {
    let text = format!(r#"{{"session":"{session}","t":"session","v":2}}"#);
    let (record, session) = (&hex_digest(text.as_bytes()), key(session));
    let session = session.id().as_str();
    let path = ledger_path(LedgerPath::Session { session, record });
    (path.unwrap(), text.into_bytes())
}

/// A session entry of a newer version that also names the session above.
pub fn newer_entry_under(session: &str, parent: &str) -> Newer {
    let text = format!(r#"{{"parent":"{parent}","session":"{session}","t":"session","v":2}}"#);
    let (record, session) = (&hex_digest(text.as_bytes()), key(session));
    let session = session.id().as_str();
    let path = ledger_path(LedgerPath::Session { session, record });
    (path.unwrap(), text.into_bytes())
}

/// A tombstone of a newer version.
pub fn newer_tombstone(session: &str) -> Newer {
    let text = format!(r#"{{"session":"{session}","t":"tombstone","v":2}}"#);
    let (record, session) = (&hex_digest(text.as_bytes()), key(session));
    let session = session.id().as_str();
    let path = ledger_path(LedgerPath::Tombstone { session, record });
    (path.unwrap(), text.into_bytes())
}

/// A link of a newer version.
pub fn newer_link(digit: char) -> Newer {
    let commit = commit(digit);
    let commit = commit.as_str();
    let text = format!(r#"{{"commit":"{commit}","t":"link","v":2}}"#);
    let record = &hex_digest(text.as_bytes());
    let path = ledger_path(LedgerPath::Link { commit, record });
    (path.unwrap(), text.into_bytes())
}

pub fn ledger<'a>(records: impl IntoIterator<Item = &'a Record>) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        ledger.insert(record.clone());
    }
    ledger
}

pub fn with_newer<'a>(ledger: &Ledger, newer: impl IntoIterator<Item = &'a Newer>) -> Ledger {
    let leaf = |path, bytes| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    };
    let leaves = newer.into_iter().map(|(path, bytes)| leaf(path, bytes));
    let read = Ledger::read(leaves.chain([leaf("format", LEDGER_FORMAT)])).unwrap();
    ledger.merge(&read).unwrap()
}

/// Everything that a selection depends on.
#[derive(Debug, Clone)]
pub struct World {
    pub local: Ledger,
    pub remote: Ledger,
    pub level: Level,
    pub states: States,
    pub commits: BTreeMap<CommitId, Standing>,
    pub here: Snapshots,
    pub there: Trees,
}

/// An item that is held back, as a test names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Record(String),
    Session(&'static str),
    Snapshot(&'static str, usize),
    Ref(&'static str),
}

pub fn of(record: &Record) -> What {
    What::Record(record.path().to_string())
}

/// A whole selection, as a test states it. The order of the records does not matter: they are sorted by path here.
#[derive(Default)]
pub struct Expected<'a> {
    pub records: Vec<&'a Record>,
    /// The session, the number of the snapshot, its size and its redactions.
    pub snapshots: Vec<(&'static str, usize, u64, u64)>,
    pub held: Vec<(What, Why)>,
}

impl World {
    /// Nothing anywhere, and a remote that may have everything.
    pub fn new() -> World {
        World {
            local: Ledger::new(),
            remote: Ledger::new(),
            level: Level::All,
            states: States::new(),
            commits: BTreeMap::new(),
            here: Snapshots::new(),
            there: Trees::new(),
        }
    }

    pub fn local<'a>(mut self, records: impl IntoIterator<Item = &'a Record>) -> World {
        self.local = self.local.merge(&ledger(records)).unwrap();
        self
    }

    /// Records that both have, as after the merge of step 4.
    pub fn both<'a>(mut self, records: impl IntoIterator<Item = &'a Record>) -> World {
        let records = ledger(records);
        self.local = self.local.merge(&records).unwrap();
        self.remote = self.remote.merge(&records).unwrap();
        self
    }

    pub fn newer_local(mut self, newer: &Newer) -> World {
        self.local = with_newer(&self.local, [newer]);
        self
    }

    pub fn newer_both(mut self, newer: &Newer) -> World {
        self.remote = with_newer(&self.remote, [newer]);
        self.newer_local(newer)
    }

    pub fn level(mut self, level: Level) -> World {
        self.level = level;
        self
    }

    pub fn state(mut self, session: &str, state: State) -> World {
        self.states.insert(key(session).id().clone(), state);
        self
    }

    pub fn answer(mut self, digit: char, standing: Standing) -> World {
        self.commits.insert(commit(digit), standing);
        self
    }

    pub fn here(mut self, session: &str, numbers: &[usize]) -> World {
        self.here.insert(key(session).id().clone(), ids(numbers));
        self
    }

    pub fn there(self, session: &str, numbers: &[usize]) -> World {
        self.tree(session, Tree::Holds(ids(numbers)))
    }

    pub fn tree(mut self, session: &str, tree: Tree) -> World {
        self.there.insert(key(session).id().clone(), tree);
        self
    }

    /// The snapshots that a readable tree on the remote holds.
    pub fn held_there(&self, session: &SessionKey) -> BTreeSet<SnapshotId> {
        match self.there.get(session.id()) {
            Some(Tree::Holds(held)) => held.clone(),
            _ => BTreeSet::new(),
        }
    }

    /// What step 7 does after the selected records are on the remote: for each session that it visits, its push. The host
    /// knows what the readable trees hold, unless `is_unknown`.
    pub fn pushes(&self, is_unknown: bool) -> BTreeMap<SessionKey, Push> {
        let selection = self.select();
        let known = self.local.merge(&self.remote).unwrap();
        let ledger = after(&self.remote, &self.local, &selection).unwrap();
        let there = self.there.iter().filter(|(_, tree)| **tree != Tree::Absent);
        let refs = there.map(|(id, tree)| {
            let held = match tree {
                Tree::Holds(held) if !is_unknown => Some(held.clone()),
                _ => None,
            };
            (id.clone(), held)
        });
        let visited = sessions_to_visit(&Visit {
            ledger: &ledger,
            known: &known,
            selection: &selection,
            refs: &refs.collect(),
        });
        let push = |session: SessionKey| {
            let sent = selection
                .snapshots
                .iter()
                .filter(|one| one.session == session);
            let selected = sent.map(|one| one.snapshot.clone()).collect();
            let ask = |not_moved| {
                session_push(&SessionPush {
                    session: &session,
                    ledger: &ledger,
                    known: &known,
                    tree: self.there.get(session.id()).unwrap_or(&Tree::Absent),
                    selected: &selected,
                    not_moved,
                })
            };
            let push = match ask(false) {
                Push::LookAgain => ask(true),
                push => push,
            };
            (session, push)
        };
        visited.into_iter().map(push).collect()
    }

    pub fn select(&self) -> Selection {
        select(&Input {
            local: &self.local,
            remote: &self.remote,
            level: self.level,
            states: &self.states,
            commits: &self.commits,
            here: &self.here,
            there: &self.there,
        })
    }

    /// The selection is exactly what is expected, in the fixed order.
    #[track_caller]
    pub fn gives(&self, expected: Expected<'_>) {
        let selection = self.select();
        let mut paths: Vec<&str> = expected.records.iter().map(|one| one.path()).collect();
        paths.sort();
        let sent: Vec<&str> = selection.records.iter().map(|path| path.as_str()).collect();
        assert_eq!(sent, paths, "the records sent");
        let sent: Vec<_> = selection
            .snapshots
            .iter()
            .map(|one| {
                (
                    one.session.clone(),
                    one.snapshot.clone(),
                    one.bytes,
                    one.redactions,
                )
            })
            .collect();
        let snapshots: Vec<_> = expected
            .snapshots
            .iter()
            .map(|(session, number, bytes, redactions)| {
                (key(session), snapshot(*number), *bytes, *redactions)
            })
            .collect();
        assert_eq!(sent, snapshots, "the snapshots sent");
        let held: Vec<(What, Why)> = selection
            .held
            .iter()
            .map(|held| (named(&held.what), held.why))
            .collect();
        assert_eq!(held, expected.held, "what is held back");
    }
}

fn named(item: &Item) -> What {
    let name = |session: &SessionKey| {
        let mut names = [ROOT, SUB, DEEP, OTHER].into_iter();
        names.find(|name| *name == session.as_str()).unwrap()
    };
    match item {
        Item::Record(path) => What::Record(path.as_str().to_string()),
        Item::Session(session) => What::Session(name(session)),
        Item::Ref(session) => What::Ref(name(session)),
        Item::Snapshot(session, id) => {
            let number = usize::from_str_radix(id.as_str(), 16).unwrap();
            What::Snapshot(name(session), number)
        }
    }
}
