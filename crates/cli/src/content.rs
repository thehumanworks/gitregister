//! What this store holds of sessions: their manifests, and the first prompt of a transcript.
//!
//! `Store::read_session` answers for one session with four commands of Git. A list has many sessions, so here one command
//! measures what is asked for of all of them and one reads it.
//!
//! This is for now: only `host` should run Git on the store. The packet that makes the reads of the store cheaper moves
//! this file into it.

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::{Entries, Entry, Format, Kind, Limits, entries};
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::{Content as Bytes, Leaf, Ledger, MODE_FILE, Stored};
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{Body, EnvelopeKey, Manifest, Parsed, parse};
use register_core::session_tree::{SessionTree, SessionTreeProblem};
use register_host::{Host, HostError, Layout, Object, ObjectKind, Repo, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{FORMAT_PATH, SessionPath, session_path, session_ref};
use register_kernel::sha256::hex_digest;

use crate::place::open;

/// The most bytes that one command of Git is asked for, so that its output is far from what the host takes.
const MOST_AT_ONCE: u64 = 64 * 1024 * 1024;

/// The most commits whose records one command lists.
const MOST_COMMITS_AT_ONCE: usize = 1_000;

/// What the store holds of the snapshot that a reader shows.
#[derive(Clone)]
pub enum Content {
    /// The manifest, and the transcript under its object ID.
    Here(Box<Held>),
    /// The snapshot is not in this clone.
    NotHere,
    /// A newer version wrote the session tree, and this version cannot read it.
    Newer,
    /// What is there is not what the ledger or its own manifest describes.
    Damaged,
}

/// A snapshot whose content is here. Its transcript has the size that the manifest states; its bytes were not read.
#[derive(Clone)]
pub struct Held {
    pub manifest: Manifest,
    transcript: Object,
}

/// Looks for the snapshots that are shown of these sessions, and gives an answer for each. A session of which nothing is
/// shown has no content here.
pub fn contents<H: Host>(
    machine: &mut H,
    layout: &Layout,
    sessions: &[&SessionFacts],
) -> Result<Vec<Content>, StoreError> {
    let mut found = vec![Content::NotHere; sessions.len()];
    let current = sessions.iter().enumerate();
    let current: Vec<(usize, &SessionFacts, &Current)> = current
        .filter_map(|(place, facts)| match &facts.standing {
            Standing::Current(current) => Some((place, *facts, current)),
            _ => None,
        })
        .collect();
    if current.is_empty() {
        return Ok(found);
    }
    // Git follows the ref of each session by itself, and a session without one has no path in it.
    let names: Vec<String> = current
        .iter()
        .flat_map(|(_, facts, current)| {
            let name = session_ref(facts.key.id().as_str()).unwrap_or_default();
            paths(current).map(|path| format!("{name}:{path}"))
        })
        .collect();
    let objects = open(machine, layout).measure(&names)?;
    let small = objects
        .iter()
        .enumerate()
        // The third of each three is the transcript.
        .filter(|(number, _)| number % 3 != 2)
        .filter_map(|(_, object)| object.as_ref())
        .filter(|object| object.kind == ObjectKind::Blob)
        .filter(|object| object.size <= MAX_CANONICAL_BYTES as u64);
    let loaded = load(machine, small)?;
    for ((place, facts, current), objects) in current.iter().zip(objects.as_chunks::<3>().0) {
        found[*place] = judge(facts, current, objects, &loaded);
    }
    Ok(found)
}

/// The sessions that the links and voids of these commits name. It judges nothing: it only tells what to ask the ledger
/// for together with the commits, which takes half the commands of two reads.
pub fn sessions_of(
    machine: &mut impl Host,
    head: &CommitId,
    commits: &[CommitId],
) -> Result<BTreeSet<SessionId>, StoreError> {
    let mut blobs = Vec::new();
    // So many paths fit into the arguments of a program everywhere.
    for commits in commits.chunks(MOST_COMMITS_AT_ONCE) {
        let directories: Vec<String> = commits
            .iter()
            .map(CommitId::as_str)
            .flat_map(|id| {
                let fan_out = id.get(..2).unwrap_or_default();
                ["links", "voids"].map(|class| format!("{class}/{fan_out}/{id}/"))
            })
            .collect();
        let mut args = vec!["ls-tree", "-l", "-z", head.as_str()];
        args.extend(directories.iter().map(String::as_str));
        let output = machine.git(Repo::Store, &args, b"")?;
        if output.status != 0 {
            return Err(StoreError::Host(HostError::GitFailed {
                operation: "ls-tree",
                status: output.status,
            }));
        }
        let listed = String::from_utf8_lossy(&output.stdout);
        blobs.extend(listed.split('\0').filter_map(listed_blob));
    }
    let loaded = load(machine, blobs.iter())?;
    let session = |bytes: &Vec<u8>| match parse(bytes).ok()? {
        Parsed::Known(record) => match record.body() {
            Body::Link(link) => Some(link.session().id().clone()),
            Body::Void(void) => Some(void.session().id().clone()),
            Body::Session(_) | Body::Tombstone(_) => None,
        },
        Parsed::Unknown { .. } => None,
    };
    Ok(loaded.values().filter_map(session).collect())
}

/// Reads `<mode> blob <id> <size>`, a tab and the path. What is too large for a record is none.
fn listed_blob(line: &str) -> Option<Object> {
    let mut words = line.split_once('\t')?.0.split_ascii_whitespace().skip(1);
    if words.next()? != "blob" {
        return None;
    }
    let id = words.next()?.to_string();
    let size = words.next()?.parse().ok()?;
    let kind = ObjectKind::Blob;
    (size <= MAX_CANONICAL_BYTES as u64).then_some(Object { id, kind, size })
}

/// Whether the store has to be read again: something is not here, and the ledger is not at `head` any more, where it was
/// read. A capture that replaced a snapshot meanwhile makes the old one look as if it had never been here.
pub fn has_moved<H: Host>(
    machine: &mut H,
    layout: &Layout,
    head: &CommitId,
    contents: &[Content],
) -> Result<bool, StoreError> {
    let is_missing = |one: &Content| !matches!(one, Content::Here(_));
    if !contents.iter().any(is_missing) {
        return Ok(false);
    }
    Ok(open(machine, layout).ledger_head()?.as_ref() != Some(head))
}

/// Whether the ledger has a record of a newer format that can be about any session. One of a class that this version does
/// not know has no key that it can read, and a link or a withdrawal says only which commit it is about.
pub fn has_records_of_any_session(ledger: &Ledger) -> bool {
    let mut records = ledger.records_under("");
    records.any(|(_, stored)| match stored {
        Stored::Known(_) => false,
        Stored::Unknown { key, .. } => !matches!(key, Some(EnvelopeKey::Session(_))),
    })
}

/// The sessions with a link to or a withdrawal from one of these commits, or from any, about which there is also a link or a
/// withdrawal of a newer format. It can add, withdraw or bring back a link of theirs.
pub fn touched_sessions(
    ledger: &Ledger,
    commits: Option<&BTreeSet<CommitId>>,
) -> BTreeSet<SessionKey> {
    let pairs = ledger.pairs().into_iter().filter(|pair| {
        commits.is_none_or(|commits| commits.contains(pair.commit()))
            && ledger.has_unknown_format_of_commit(pair.commit())
    });
    pairs.map(|pair| pair.session().clone()).collect()
}

/// Where the format of a session tree and the two files of the shown snapshot are.
fn paths(current: &Current) -> [String; 3] {
    let snapshot = current.shown.as_str();
    [
        FORMAT_PATH.to_string(),
        session_path(SessionPath::Manifest { snapshot }).unwrap_or_default(),
        session_path(SessionPath::Transcript { snapshot }).unwrap_or_default(),
    ]
}

/// What the files of one session are worth. The rules for a session tree decide, on a tree that has these files alone.
fn judge(
    facts: &SessionFacts,
    current: &Current,
    objects: &[Option<Object>; 3],
    loaded: &BTreeMap<String, Vec<u8>>,
) -> Content {
    let paths = paths(current);
    let [format, manifest, transcript] = objects;
    if format.is_none() && manifest.is_none() && transcript.is_none() {
        // The session has no ref here.
        return Content::NotHere;
    }
    let bytes = |object: &Object| loaded.get(&object.id).map(Vec::as_slice);
    let stated = manifest.as_ref().and_then(bytes);
    let stated = stated.and_then(|bytes| Manifest::parse(bytes).ok());
    let stated = stated.as_ref().map(|one| one.body().transcript().sha256());
    let leaves = paths.iter().zip(objects).filter_map(|(path, object)| {
        let object = object.as_ref()?;
        let content = match bytes(object) {
            Some(bytes) => Bytes::Bytes(bytes),
            None => Bytes::Measured {
                // Only a blob is a file.
                bytes: match object.kind {
                    ObjectKind::Blob => object.size,
                    _ => u64::MAX,
                },
                sha256: stated.unwrap_or_default(),
            },
        };
        Some(Leaf {
            path,
            mode: MODE_FILE,
            content,
        })
    });
    match SessionTree::read(&facts.key, leaves) {
        Err(error) if error.problem == SessionTreeProblem::Newer => Content::Newer,
        Err(_) => Content::Damaged,
        Ok(tree) => match (tree.manifest(&current.shown), transcript) {
            (Some(manifest), Some(transcript)) if current.is_described_by(manifest) => {
                Content::Here(Box::new(Held {
                    manifest: manifest.clone(),
                    transcript: transcript.clone(),
                }))
            }
            (Some(_), _) => Content::Damaged,
            (None, _) => Content::NotHere,
        },
    }
}

/// How each session began, as its person wrote it: the text of the first prompt. None when the transcript has none, or is
/// not the one that its manifest describes.
pub fn first_prompts(
    machine: &mut impl Host,
    held: &[&Held],
) -> Result<Vec<Option<String>>, StoreError> {
    let mut found = Vec::new();
    let mut rest = held;
    while !rest.is_empty() {
        let mut bytes: u64 = 0;
        let fits = |held: &&&Held| {
            bytes = bytes.saturating_add(held.transcript.size);
            bytes <= MOST_AT_ONCE
        };
        // One that is larger than that is read alone.
        let count = rest.iter().take_while(fits).count().max(1);
        let (now, later) = rest.split_at(count);
        let loaded = load(machine, now.iter().map(|held| &held.transcript))?;
        found.extend(now.iter().map(|held| first_prompt(held, &loaded)));
        rest = later;
    }
    Ok(found)
}

fn first_prompt(held: &Held, loaded: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    let stated = held.manifest.body().transcript();
    let bytes = loaded.get(&held.transcript.id)?;
    if hex_digest(bytes) != stated.sha256() {
        return None;
    }
    let mut entries = read(&held.manifest, bytes).ok()?;
    let prompt = entries.find(|entry: &Entry| entry.kind == Kind::Prompt && entry.text.is_some());
    prompt?.text
}

/// The entries of a stored transcript.
pub fn read<'t>(
    manifest: &Manifest,
    transcript: &'t [u8],
) -> Result<Entries<'t>, register_adapters::AdapterError> {
    let format = Format::parse(manifest.body().transcript().format())?;
    entries(format, transcript, Limits::TRANSCRIPT)
}

/// The content of blobs of the store whose sizes are known, by object ID.
fn load<'o>(
    machine: &mut impl Host,
    blobs: impl Iterator<Item = &'o Object>,
) -> Result<BTreeMap<String, Vec<u8>>, StoreError> {
    // Two sessions can have one blob, such as the file `format`.
    let blobs: BTreeMap<&str, u64> = blobs.map(|blob| (blob.id.as_str(), blob.size)).collect();
    let mut waiting = blobs.into_iter().peekable();
    let mut loaded = BTreeMap::new();
    while waiting.peek().is_some() {
        let mut asked = String::new();
        let mut now = Vec::new();
        let mut bytes: u64 = 0;
        while let Some((id, size)) = waiting.next_if(|(_, size)| {
            bytes = bytes.saturating_add(*size);
            now.is_empty() || bytes <= MOST_AT_ONCE
        }) {
            asked.push_str(id);
            asked.push('\n');
            now.push((id, size));
        }
        let output = machine.git(Repo::Store, &["cat-file", "--batch"], asked.as_bytes())?;
        if output.status != 0 {
            return Err(StoreError::Host(HostError::GitFailed {
                operation: "cat-file",
                status: output.status,
            }));
        }
        take_apart(output.stdout, &now, &mut loaded).ok_or(StoreError::Unexpected {
            operation: "cat-file",
        })?;
    }
    Ok(loaded)
}

/// Reads `<id> blob <size>`, a line feed, the content and a line feed for each of the blobs that were asked for.
fn take_apart(
    mut printed: Vec<u8>,
    asked: &[(&str, u64)],
    loaded: &mut BTreeMap<String, Vec<u8>>,
) -> Option<()> {
    let mut at = 0;
    for (id, size) in asked {
        let head = format!("{id} blob {size}\n");
        at = at
            + printed
                .get(at..)?
                .starts_with(head.as_bytes())
                .then_some(head.len())?;
        let end = at + usize::try_from(*size).ok()?;
        if printed.get(end) != Some(&b'\n') {
            return None;
        }
        if asked.len() == 1 {
            // A transcript can be large, so there is no second copy of it.
            printed.truncate(end);
            printed.drain(..at);
            loaded.insert(id.to_string(), printed);
            return Some(());
        }
        loaded.insert(id.to_string(), printed.get(at..end)?.to_vec());
        at = end + 1;
    }
    Some(())
}
