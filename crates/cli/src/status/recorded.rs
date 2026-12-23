//! What the ledger says, counted (REQ-QUERY-009, REQ-NFR-005).

use register_core::ids::SessionId;
use register_core::ledger::{Ledger, TreeError, TreeProblem};
use register_host::{Host, HostError, Layout, Limits, Repo, Store, StoreError};
use register_kernel::names::{SessionPath, session_path, session_ref};

use crate::tally::{Opening, Paths, Tally};

/// The most records that are opened. A larger ledger is counted by the paths of its records.
pub const MAX_OPENED: usize = 10_000;

const LS_TREE: &str = "ls-tree";
const CAT_FILE: &str = "cat-file";

/// What is recorded, and what of it is here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recorded {
    pub tally: Tally,
    /// How many of the sessions have no transcript in this store.
    pub without_transcript: usize,
    /// True when there can be more of them.
    pub more_without_transcript: bool,
}

/// Counts what the ledger holds now, and opens at most `limit` of its records.
pub fn read<H: Host>(host: &mut H, layout: &Layout, limit: usize) -> Result<Recorded, StoreError> {
    let Some(head) = Store::new(host, layout, Limits::default()).ledger_head()? else {
        return Ok(Recorded::default());
    };
    let args = [LS_TREE, "-r", "-z", "--name-only", head.as_str()];
    let printed = ask(host, LS_TREE, &args, b"")?;
    let paths = Paths::read(&printed).map_err(|path| StoreError::Ledger {
        commit: head.clone(),
        error: TreeError {
            path,
            problem: TreeProblem::Shape,
        },
    })?;
    let opening = paths.opening(limit);
    let mut store = Store::new(host, layout, Limits::default());
    // The second also checks the format of the ledger when there is nothing to open.
    let opened: Ledger = match &opening {
        Opening::All => store.read_ledger(&head)?,
        Opening::Some(groups) => {
            let (commits, sessions) = paths.members(*groups);
            store.read_ledger_part(&head, &commits, &sessions)?.ledger
        }
    };
    let tally = paths.tally(&opening, &opened);
    let (without_transcript, is_exact) = without_transcript(host, &tally)?;
    Ok(Recorded {
        without_transcript,
        more_without_transcript: !is_exact || tally.more_sessions,
        tally,
    })
}

/// How many sessions lack the transcript of the snapshot that a reader shows. Where the ledger was not opened that
/// snapshot is not known. Any content of the session counts then, and the number is a lower bound (false).
fn without_transcript(host: &mut impl Host, tally: &Tally) -> Result<(usize, bool), StoreError> {
    let mut names = String::new();
    for (session, shown) in &tally.sessions {
        let snapshot = shown.as_ref().map(|snapshot| snapshot.as_str());
        names.extend(transcript(session, snapshot));
        names.push('\n');
    }
    if names.is_empty() {
        return Ok((0, true));
    }
    let printed = ask(
        host,
        CAT_FILE,
        &[CAT_FILE, "--batch-check"],
        names.as_bytes(),
    )?;
    let lines = printed.split(|byte| *byte == b'\n');
    let lines: Vec<&[u8]> = lines.filter(|line| !line.is_empty()).collect();
    if lines.len() != tally.sessions.len() {
        return Err(StoreError::Unexpected {
            operation: CAT_FILE,
        });
    }
    let (mut missing, mut is_exact) = (0, true);
    for (line, shown) in lines.iter().zip(tally.sessions.values()) {
        if line.ends_with(b" missing") {
            missing += 1;
        } else {
            is_exact &= shown.is_some();
        }
    }
    Ok((missing, is_exact))
}

/// The name of an object that is there when the transcript is.
fn transcript(session: &SessionId, snapshot: Option<&str>) -> Option<String> {
    let name = session_ref(session.as_str())?;
    Some(match snapshot {
        Some(snapshot) => {
            let path = session_path(SessionPath::Transcript { snapshot })?;
            format!("{name}:{path}")
        }
        None => name,
    })
}

fn ask(
    host: &mut impl Host,
    operation: &'static str,
    args: &[&str],
    input: &[u8],
) -> Result<Vec<u8>, StoreError> {
    let output = host.git(Repo::Store, args, input)?;
    match output.status {
        0 => Ok(output.stdout),
        status => Err(HostError::GitFailed { operation, status }.into()),
    }
}
