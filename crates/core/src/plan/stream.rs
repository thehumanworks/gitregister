//! The stream for `git fast-import` (ARCHITECTURE section 5.1, step 1).
//!
//! It creates objects and temporary refs and moves no other ref. It has no way to say that a file goes away: the only
//! change it knows is `M`, which puts a file at a path. All content is counted (`data <count>`), so nothing in it can
//! end the stream or start a command.

use std::collections::BTreeSet;

use register_kernel::names::{FORMAT_PATH, LEDGER_FORMAT};

use super::{Addition, File, Run, SessionCommit, StorePlan, TempRef, Transcript};
use crate::ids::CommitId;

/// The author and the committer of a ledger commit (FORMATS section 3, "The commit").
pub(crate) const WRITER: &str = "gitregister <gitregister@localhost>";

/// The objects of a plan on their way into the store. It has no `Debug`, because it holds transcripts.
#[derive(Clone)]
pub struct Import<'p> {
    plan: &'p StorePlan<'p>,
    added: Vec<&'p str>,
    /// The commits of the stream, in the order in which Git prints their IDs.
    commits: Vec<TempRef>,
    stream: Vec<u8>,
}

/// The objects of a plan once they are in the store.
#[derive(Clone)]
pub struct Written<'p> {
    pub(super) plan: &'p StorePlan<'p>,
    /// The paths that are new in the ledger.
    pub(super) added: Vec<&'p str>,
    /// Each new commit with the temporary ref that holds it.
    pub(super) commits: Vec<(TempRef, CommitId)>,
}

impl StorePlan<'_> {
    /// The objects to write under the temporary refs of `run`. The ledger has the records at the paths `present`
    /// already, and they are left out.
    pub fn import(&self, run: Run, present: &BTreeSet<&str>) -> Import<'_> {
        let new = self.files().filter(|(path, _)| !present.contains(path));
        let new: Vec<(&str, &[u8])> = new.collect();
        let mut stream = Stream::default();
        // Without a ledger the merged one is taken as it is.
        let is_taken = self.base.is_none() && self.merged().is_some();
        let joins = matches!(
            &self.addition,
            Addition::Records {
                joined: Some(_),
                ..
            }
        );
        if (!new.is_empty() || joins) && !is_taken {
            stream.start(TempRef { run, session: None });
            self.write_ledger(&mut stream, &new);
        }
        for (id, change) in &self.sessions {
            if let Some(commit) = &change.new {
                let session = Some(id.clone());
                stream.start(TempRef { run, session });
                write_session(&mut stream, commit);
            }
        }
        let (commits, bytes) = stream.finish();
        Import {
            plan: self,
            added: new.into_iter().map(|(path, _)| path).collect(),
            commits,
            stream: bytes,
        }
    }

    fn write_ledger(&self, stream: &mut Stream, new: &[(&str, &[u8])]) {
        let when = self.at.seconds();
        stream.line(&format!("author {WRITER} {when} +0000"));
        stream.line(&format!("committer {WRITER} {when} +0000"));
        stream.data(format!("{}\n", self.word()).as_bytes());
        for (command, parent) in [("from", self.base()), ("merge", self.second_parent())] {
            if let Some(parent) = parent {
                stream.line(&format!("{command} {}", parent.as_str()));
            }
        }
        if self.base.is_none() {
            stream.file(FORMAT_PATH, LEDGER_FORMAT);
        }
        for (path, bytes) in new {
            stream.file(path, bytes);
        }
    }
}

fn write_session(stream: &mut Stream, commit: &SessionCommit<'_>) {
    // No `from`, so the commit has no parent.
    stream.line(&commit.people);
    stream.data(commit.message.as_bytes());
    for (path, file) in &commit.files {
        match file {
            File::Own(bytes) => stream.file(path, bytes),
            File::Transcript(Transcript::New(redacted)) => stream.file(path, redacted.as_bytes()),
            File::Transcript(Transcript::Hashed(hashed)) => stream.file(path, hashed.as_bytes()),
            File::Transcript(Transcript::Kept(blob)) => {
                stream.line(&format!("M 100644 {} {path}", blob.as_str()));
            }
        }
    }
}

impl<'p> Import<'p> {
    /// The input of `git fast-import`, or none when there is no commit to make. Git answers with the ID of each
    /// commit on a line of its own.
    pub fn stream(&self) -> Option<&[u8]> {
        (!self.commits.is_empty()).then_some(self.stream.as_slice())
    }

    /// What is in the store after Git printed `printed`, or none when that is not one commit ID for each commit of the
    /// stream. Without a stream nothing was printed.
    pub fn written(self, printed: &[u8]) -> Option<Written<'p>> {
        let lines = std::str::from_utf8(printed).ok()?.lines();
        let ids: Vec<CommitId> = lines.map(CommitId::new).collect::<Option<_>>()?;
        (ids.len() == self.commits.len()).then(|| Written {
            plan: self.plan,
            added: self.added,
            commits: self.commits.into_iter().zip(ids).collect(),
        })
    }
}

impl<'p> Written<'p> {
    /// The paths that the ledger gets, sorted.
    pub fn added(&self) -> &[&'p str] {
        &self.added
    }

    /// The new ledger commit, when there is one.
    pub fn ledger_commit(&self) -> Option<&CommitId> {
        let mut commits = self.commits.iter();
        let of_ledger = commits.find(|(place, _)| place.session.is_none());
        of_ledger.map(|(_, id)| id)
    }
}

/// The text being written.
#[derive(Default)]
struct Stream {
    commits: Vec<TempRef>,
    bytes: Vec<u8>,
}

impl Stream {
    /// Ends the commit before, if there is one, and starts the next.
    fn start(&mut self, place: TempRef) {
        self.ask();
        if self.commits.is_empty() {
            // A stream that breaks off is an error and not a shorter stream.
            self.line("feature done");
        }
        self.line(&format!("commit {}", place.name()));
        self.commits.push(place);
        self.line(&format!("mark :{}", self.commits.len()));
    }

    /// Asks for the ID of the last commit.
    fn ask(&mut self) {
        if !self.commits.is_empty() {
            self.line(&format!("get-mark :{}", self.commits.len()));
        }
    }

    fn finish(mut self) -> (Vec<TempRef>, Vec<u8>) {
        self.ask();
        self.line("done");
        (self.commits, self.bytes)
    }

    fn line(&mut self, text: &str) {
        self.bytes.extend_from_slice(text.as_bytes());
        self.bytes.push(b'\n');
    }

    fn data(&mut self, bytes: &[u8]) {
        self.line(&format!("data {}", bytes.len()));
        self.bytes.extend_from_slice(bytes);
        self.bytes.push(b'\n');
    }

    fn file(&mut self, path: &str, bytes: &[u8]) {
        self.line(&format!("M 100644 inline {path}"));
        self.data(bytes);
    }
}
