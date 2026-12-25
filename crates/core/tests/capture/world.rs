//! A repository in memory: a ledger, the content of one session, and the state file. It does with a decision what the
//! shell does, so that a test can say what follows what. Its transcripts have a small format of their own.

use std::collections::BTreeMap;

use register_core::capture::{
    Captured, Decision, Facts, Given, Known, Limits, Prepared, Refusal, Rules, Settings, Source,
    Stored, Unread, Writing, decide, prepare, to_compare,
};
use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::{self, Json};
use register_core::ledger::Ledger;
use register_core::plan::{BlobId, Snapshot, Transcript};
use register_core::record::{Body, Manifest, Provider, Record, Tombstone, derive_prompt};
use register_kernel::redact::Redacted;

pub const PATH: &str = "/home/me/run.jsonl";
/// In nanoseconds.
pub const SECOND: u64 = 1_000_000_000;
pub const FORMAT: &str = "test-jsonl";
pub const LIMITS: Limits = Limits {
    bytes: 1 << 20,
    lines: 1000,
    line: json::Limits::TRANSCRIPT_LINE,
};
/// A secret of a built-in kind, in two parts so that no secret scanner reports this file.
pub const TOKEN: &str = concat!("ghp", "_0123456789abcdefghijklmnopqrstuvwxyz");

pub fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

pub fn key() -> SessionKey {
    SessionKey::new("tester:one").unwrap()
}

pub fn rules(literals: &[&str]) -> Rules {
    let literals: Vec<String> = literals.iter().map(|text| text.to_string()).collect();
    Rules::new(&literals, &[], "1.0").unwrap()
}

/// The first line: the session and what else it says.
pub fn header(more: &str) -> String {
    format!("{{\"session\":\"tester:one\"{more}}}\n")
}

/// A prompt, with a time when there is one.
pub fn prompt(text: &str, at: Option<u64>) -> String {
    let at = at.map_or(String::new(), |at| format!(",\"at\":{at}"));
    format!(
        "{{\"prompt\":{}{at}}}\n",
        json::write(&Json::String(text.into()))
    )
}

/// Reads the format of these tests.
pub fn read(format: &str, _: Given<'_>, transcript: &Redacted) -> Result<Facts, Unread> {
    facts_of(format, transcript).ok_or(Unread::NoTranscript)
}

fn facts_of(format: &str, transcript: &Redacted) -> Option<Facts> {
    assert_eq!(format, FORMAT);
    let lines = transcript.as_str().lines();
    let mut values = lines.map(|line| json::parse(line.as_bytes(), LIMITS.line).ok());
    let header = values.next()??;
    let session = SessionKey::new(header.get("session")?.as_str()?)?;
    let parent = match header.get("parent") {
        Some(native) => {
            let native = native.as_str()?;
            Some(SessionKey::new(&format!(
                "{}:{native}",
                session.provider()
            ))?)
        }
        None => None,
    };
    let agent = header.get("agent").and_then(Json::as_str);
    let agent = agent.and_then(Provider::clean);
    let mut facts = Facts {
        is_session_given: false,
        provider: Provider::new(session.provider(), agent.as_deref(), None, None, None).ok()?,
        session,
        parent,
        times: None,
        prompts: 0,
        responses: 2,
        tools: 3,
        tokens: Some(4),
        directories: Vec::new(),
        has_more_directories: header.get("more").is_some(),
        files: Vec::new(),
        has_more_files: header.get("moreFiles").is_some(),
        title: None,
        prompt: None,
    };
    let directory = header.get("cwd").and_then(Json::as_str);
    facts.directories.extend(directory.map(str::to_string));
    for value in values.flatten() {
        if let Some(at) = value.get("at").and_then(Json::as_u64) {
            let (first, last) = facts.times.unwrap_or((time(at), time(at)));
            facts.times = Some((first.min(time(at)), last.max(time(at))));
        }
        if let Some(file) = value.get("file").and_then(Json::as_str) {
            facts.files.push(file.to_string());
        }
        if let Some(text) = value.get("prompt").and_then(Json::as_str) {
            facts.prompts += 1;
            facts.title.get_or_insert(text.to_string());
            facts.prompt = facts.prompt.or_else(|| derive_prompt(text));
        }
    }
    Some(facts)
}

pub fn source(bytes: &[u8], modified: u64) -> Source<'_> {
    // The key of every session here, which lives as long as the tests.
    static KEY: std::sync::LazyLock<SessionKey> = std::sync::LazyLock::new(key);
    Source {
        path: PATH,
        bytes,
        size: bytes.len() as u64,
        parts: &[],
        modified: time(modified),
        settled: Some(modified * SECOND),
        format: FORMAT,
        session: &KEY,
        directory: None,
        is_outside: false,
    }
}

pub fn prepared<'a>(source: Source<'a>, rules: &Rules) -> Result<Prepared<'a>, Refusal> {
    let settings = Settings {
        rules,
        limits: LIMITS,
        worktrees: &["/work/project".to_string()],
    };
    prepare(source, &settings, read)
}

#[derive(Clone, Default)]
pub struct World {
    pub ledger: Ledger,
    /// The snapshots in the session tree.
    pub tree: BTreeMap<SnapshotId, (Manifest, Vec<u8>)>,
    pub captured: Option<Captured>,
    /// How many transcripts were read from the store.
    pub loaded: usize,
}

impl World {
    /// The decision, with everything that the shell has to find out for it.
    pub fn decide(&mut self, prepared: &Prepared<'_>) -> Decision {
        let state = self.ledger.session(prepared.session());
        let current = state.as_ref().map_or(&[][..], |state| state.current());
        let local = self.tree.iter().filter(|(id, _)| current.contains(id));
        let local: Vec<Manifest> = local.map(|(_, (manifest, _))| manifest.clone()).collect();
        let known = Known {
            state: state.as_ref(),
            local: &local,
            captured: self.captured.as_ref(),
        };
        let wanted = to_compare(prepared, &known);
        self.loaded += wanted.len();
        let longer: Vec<Stored<'_>> = wanted
            .iter()
            .map(|snapshot| Stored {
                snapshot,
                transcript: &self.tree[snapshot].1,
            })
            .collect();
        decide(prepared, &known, &longer).unwrap()
    }

    /// Writes what a decision says, and checks that there is a plan for it.
    pub fn write(&mut self, prepared: &Prepared<'_>, writing: &Writing) {
        let blob = BlobId::new(&"a".repeat(40)).unwrap();
        let kept = writing.kept.iter().map(|id| Snapshot {
            manifest: self.tree[id].0.clone(),
            transcript: Transcript::Kept(blob.clone()),
        });
        let plan = writing.plan(prepared, None, time(1), None, kept.collect());
        let plan = plan.unwrap_or_else(|error| panic!("{error}"));
        let planned: Vec<&str> = plan.files().map(|(path, _)| path).collect();
        let record: Vec<&str> = writing.record.iter().map(Record::path).collect();
        assert_eq!(planned, record);
        assert_eq!(plan.session_refs().count(), 1);

        self.tree.retain(|id, _| writing.kept.contains(id));
        let transcript = prepared.transcript().as_bytes().to_vec();
        self.tree.insert(
            writing.manifest.snapshot_id().clone(),
            (writing.manifest.clone(), transcript),
        );
        if let Some(record) = &writing.record {
            assert!(self.ledger.insert(record.clone()), "the record is new");
        }
        self.captured = Some(writing.captured.clone());
    }

    /// A whole import.
    pub fn capture(&mut self, source: Source<'_>, rules: &Rules) -> Decision {
        let prepared = prepared(source, rules).unwrap();
        let decision = self.decide(&prepared);
        match &decision {
            Decision::Write(writing) => self.write(&prepared, writing),
            Decision::Unchanged { captured, .. } => {
                if captured.is_some() {
                    self.captured = captured.clone();
                }
            }
            Decision::Purged | Decision::Known { .. } => {}
        }
        decision
    }

    /// A capture that has to give a new snapshot, and what it replaces.
    pub fn new_snapshot(&mut self, text: &str, rules: &Rules) -> (SnapshotId, Vec<SnapshotId>) {
        match self.capture(source(text.as_bytes(), 500), rules) {
            Decision::Write(writing) if writing.record.is_some() => (
                writing.manifest.snapshot_id().clone(),
                writing.manifest.body().replaces().to_vec(),
            ),
            other => panic!("not a new snapshot: {other:?}"),
        }
    }

    pub fn current(&self) -> Vec<SnapshotId> {
        let state = self.ledger.session(&key());
        state.map_or(Vec::new(), |state| state.current().to_vec())
    }

    pub fn tombstone(&mut self, snapshot: Option<&SnapshotId>) {
        let tombstone = Tombstone::new(key(), snapshot.cloned(), time(1));
        let record = Record::new(Body::Tombstone(tombstone)).unwrap();
        assert!(self.ledger.insert(record));
    }
}

/// The snapshots in the order of a ledger.
pub fn sorted(mut ids: Vec<SnapshotId>) -> Vec<SnapshotId> {
    ids.sort();
    ids
}
