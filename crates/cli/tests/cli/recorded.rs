//! Stores with something to query in them.

use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::record::{Body, Evidence, Link, LinkKind, Record, Tombstone};
use register_host::{Applied, Limits, Locked, Store};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::Disturbed;
use crate::make::adding;
use crate::plant::{self, File, file, ledger_format};
use crate::{Fixture, Ran, git, real, run_on};

pub fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

pub fn key(name: &str) -> SessionKey {
    SessionKey::new(name).unwrap()
}

/// A link of the kind that goes with its evidence.
pub fn linked(commit: &str, session: &str, evidence: &[&str], origin: Option<&str>) -> Record {
    let evidence = evidence.iter().map(|tag| Evidence::parse(tag).unwrap());
    let evidence: Vec<Evidence> = evidence.collect();
    let has = |of: fn(&Evidence) -> bool| evidence.iter().any(of);
    let kind = if has(|one| matches!(one, Evidence::Env(_) | Evidence::ToolCommit)) {
        LinkKind::Agent
    } else if has(|one| matches!(one, Evidence::Files(_))) {
        LinkKind::Assisted
    } else if has(|one| matches!(one, Evidence::Rewrite(_))) {
        LinkKind::Rewritten
    } else {
        LinkKind::Derived
    };
    let link = Link::new(
        CommitId::new(commit).unwrap(),
        key(session),
        kind,
        evidence,
        origin.map(|origin| CommitId::new(origin).unwrap()),
        vec![],
        at(1_790_700_000),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// A tombstone of a session, or of one of its snapshots.
pub fn tombstone(session: &str, snapshot: Option<&SnapshotId>) -> Record {
    let tombstone = Tombstone::new(key(session), snapshot.cloned(), at(1_795_000_000));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

/// A transcript of the generic format, that ends some minutes after the first moment of the tests.
pub fn transcript(session: &str, prompt: &str, minutes: u64) -> String {
    let (provider, id) = session.split_once(':').unwrap();
    let start = 1_790_600_000;
    let end = start + 60 * minutes;
    format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"{provider}\",\"session\":\"{id}\",\"model\":\"m-1\"}}\n{{\"kind\":\"prompt\",\"at\":{start},\"text\":\"{prompt}\"}}\n{{\"kind\":\"response\",\"at\":{end},\"text\":\"Done.\"}}\n"
    )
}

impl Fixture {
    /// The whole ID of what a name stands for in the repository of the user.
    pub fn id(&self, name: &str) -> String {
        git(&self.code, &["rev-parse", name]).trim().to_string()
    }

    /// Runs a command that has to succeed and say nothing on standard error.
    pub fn ok(&self, arguments: &[&str]) -> String {
        let ran = self.run(arguments);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
        ran.out
    }

    /// Runs a command that has to be refused, and gives what it said.
    pub fn refused(&self, arguments: &[&str]) -> String {
        let ran = self.run(arguments);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{arguments:?}");
        assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
        ran.err
    }

    /// Runs a command on a machine whose clock stands still.
    pub fn timed(&self, arguments: &[&str]) -> Ran {
        run_on(arguments, &mut Disturbed::new(&self.code))
    }

    /// Adds records to the ledger.
    pub fn add(&self, records: Vec<Record>) {
        let (mut host, layout) = (real(&self.code), self.layout());
        let mut store = Store::new(&mut host, &layout, Limits::default());
        let head = store.ledger_head().unwrap();
        let done = store.apply(&adding(head, records), Locked::Unsupported);
        assert!(matches!(done, Ok(Applied::Done(_))));
    }

    /// Records that a session is purged, as a clone has it that got the tombstone from somebody else: no ref leads to the
    /// session any more. With one it would be a purge that was cut short.
    pub fn learns_of_purge(&self, session: &str) {
        self.add(vec![tombstone(session, None)]);
        let id = key(session).id().as_str().to_string();
        let refs = git(
            self.store(),
            &["for-each-ref", "--format=%(refname)", "refs/register"],
        );
        for name in refs.lines().filter(|name| name.ends_with(&id)) {
            git(self.store(), &["update-ref", "-d", name]);
        }
    }

    /// Puts files into the ledger that no record of this version is, beside those that it has.
    pub fn plant(&self, files: &[(&str, &str)]) {
        let store = self.store();
        let ledger = self.ledger();
        let mut all: Vec<File> = vec![ledger_format()];
        all.extend(
            ledger
                .records_under("")
                .map(|(path, stored)| file(path, stored.bytes())),
        );
        all.extend(files.iter().map(|(directory, content)| {
            let (class, key) = directory.split_once('/').unwrap();
            file(plant::record_path(class, key, content.as_bytes()), content)
        }));
        let commit = plant::commit(&store, &all);
        plant::point(&store, LEDGER_REF, commit.as_str());
    }

    /// Takes the content of a session away, as in a clone that never fetched it.
    pub fn forget(&self, session: &str) {
        let name = session_ref(key(session).id().as_str()).unwrap();
        git(self.store(), &["update-ref", "-d", &name]);
    }

    /// Points a session at a tree with these files.
    pub fn replace_content(&self, session: &str, files: &[File]) {
        let name = session_ref(key(session).id().as_str()).unwrap();
        let commit = plant::commit(&self.store(), files);
        plant::point(&self.store(), &name, commit.as_str());
    }

    pub fn snapshots(&self, session: &str) -> Vec<SnapshotId> {
        self.ledger()
            .session(&key(session))
            .unwrap()
            .current()
            .to_vec()
    }

    /// A linear history of this many commits on a branch of its own.
    pub fn commits(&self, branch: &str, count: usize) {
        let mut stream = String::new();
        for number in 0..count {
            stream += &format!(
                "commit refs/heads/{branch}\ncommitter A <a@example.com> {} +0000\ndata 1\nx\n",
                1_700_000_000 + number
            );
        }
        plant::git_with(&self.code, &["fast-import", "--quiet"], stream.as_bytes());
    }
}
