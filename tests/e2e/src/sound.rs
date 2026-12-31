//! A check of a whole store against `docs/spec/FORMATS.md`, with plain Git and the harness's own hash and JSON
//! reader. It is what a second implementation would say about the store.

use std::collections::{BTreeMap, BTreeSet};

use crate::store::{Files, LEDGER, LEDGER_FORMAT, SESSION_FORMAT, snapshots_of};
use crate::{Json, Store, session_id, sha256};

/// Who writes every commit of a store (FORMATS §3, §4).
const WRITER: &str = "gitregister <gitregister@localhost>";

impl Store {
    /// Checks everything that has to hold when no command is running: Git's own check of the repository, every
    /// record, the history of the ledger, every session tree and how the two go together, and that no command
    /// left something unfinished.
    #[track_caller]
    pub fn assert_sound(&self) {
        let mut problems = self.problems(true);
        let fsck = self.git_run(&["fsck", "--strict", "--full", "--no-dangling"], b"");
        if fsck.status != Some(0) {
            problems.push(fsck.describe());
        }
        problems.extend(
            self.leftovers()
                .into_iter()
                .map(|name| format!("left behind: {name}")),
        );
        assert!(
            problems.is_empty(),
            "the store is not sound:\n{}",
            problems.join("\n")
        );
    }

    /// Checks what has to hold at any moment, also right after a writer was killed: whatever a ref points to is
    /// whole and valid by itself (DECISIONS D29).
    #[track_caller]
    pub fn assert_readable(&self) {
        let problems = self.problems(false);
        assert!(
            problems.is_empty(),
            "the store cannot be read:\n{}",
            problems.join("\n")
        );
    }

    fn problems(&self, at_rest: bool) -> Vec<String> {
        let mut problems = Vec::new();
        let refs = self.refs();
        let ledger = match refs.get(LEDGER) {
            Some(head) => {
                self.check_history(head, &mut problems);
                let files = self.files(head);
                check_ledger(&files, &mut problems);
                files
            }
            None => Files::new(),
        };
        let current = current_snapshots(&ledger);
        let mut sessions: Vec<(&str, &str)> = Vec::new();
        for (name, commit) in &refs {
            // The branches and tags of a remote are its users'. What a clone knows of remotes stays in the clone.
            let is_other = if self.is_remote() {
                !name.starts_with("refs/register/")
            } else {
                name.starts_with("refs/register/remotes/")
            };
            if name == LEDGER || is_other {
                continue;
            }
            let Some(rest) = name.strip_prefix("refs/register/sessions/") else {
                if at_rest || !name.starts_with("refs/register/tmp/") {
                    problems.push(format!("a ref that no table names: {name}"));
                }
                continue;
            };
            let id = rest.rsplit('/').next().unwrap_or_default();
            if rest != format!("{}/{id}", id.get(..2).unwrap_or_default()) {
                problems.push(format!("a session ref of the wrong shape: {name}"));
            }
            sessions.push((id, commit));
        }
        let commits: Vec<&str> = sessions.iter().map(|(_, commit)| *commit).collect();
        let trees = self.files_of(&commits);
        let commits = self.contents(&commits);
        for (((id, _), files), (_, commit)) in sessions.iter().zip(&trees).zip(&commits) {
            check_session(
                id,
                commit,
                files,
                at_rest.then_some(&current),
                &mut problems,
            );
        }
        problems
    }

    /// Every commit of the ledger: its author, its message, and that it only adds to its parents (REQ-LEDGER-001).
    fn check_history(&self, head: &str, problems: &mut Vec<String>) {
        // For each commit its data and what it changed against each parent, in one run of Git.
        let log = self.git(&[
            "log",
            "-m",
            "--raw",
            "--no-renames",
            "--no-abbrev",
            "--date=raw",
            "--format=%x01%H%x02%an <%ae> %ad%x02%cn <%ce> %cd%x02%B%x02",
            head,
        ]);
        for commit in log.split('\u{1}').skip(1) {
            let parts: Vec<&str> = commit.split('\u{2}').collect();
            let [id, author, committer, message, changes] = parts[..] else {
                problems.push(format!("a ledger commit that cannot be read: {commit:?}"));
                continue;
            };
            for who in [author, committer] {
                let is_ours = who
                    .strip_prefix(WRITER)
                    .is_some_and(|date| date.ends_with(" +0000"));
                if !is_ours {
                    problems.push(format!("ledger commit {id} was made by {who}"));
                }
            }
            if !["records\n", "merge\n", "publish\n", "purge\n", "scrub\n"].contains(&message) {
                problems.push(format!("ledger commit {id} has the message {message:?}"));
            }
            // `:<old mode> <new mode> <old ID> <new ID> <status>\t<path>`: only additions of regular files.
            for change in changes.lines().filter(|line| !line.is_empty()) {
                let is_addition = change.starts_with(":000000 100644 ") && change.contains(" A\t");
                if !is_addition {
                    problems.push(format!("ledger commit {id} does not only add: {change}"));
                }
            }
        }
    }
}

/// One session ref: the bytes of its commit and its tree (FORMATS §4), and, when `current` is given, that it
/// holds nothing but current snapshots whose entry is the projection of the manifest.
fn check_session(
    id: &str,
    commit: &[u8],
    files: &Files,
    current: Option<&BTreeMap<String, BTreeMap<String, Vec<Json>>>>,
    problems: &mut Vec<String>,
) {
    if files.get("format").map(Vec::as_slice) != Some(SESSION_FORMAT.as_bytes()) {
        problems.push(format!("session {id} has no valid format file"));
    }
    let snapshots = snapshots_of(files);
    if snapshots.is_empty() || files.len() != 1 + 2 * snapshots.len() {
        problems.push(format!(
            "session {id} holds other files: {:?}",
            files.keys()
        ));
    }
    let mut ended = 0;
    for snapshot in &snapshots {
        let bytes = &files[&format!("snapshots/{}/manifest", snapshot.id)];
        let manifest = &snapshot.manifest;
        let mut complain = |what: String| {
            problems.push(format!("snapshot {} of session {id}: {what}", snapshot.id))
        };
        if sha256::hex(bytes) != snapshot.id {
            complain("the manifest has another hash".to_string());
        }
        if manifest.canonical().as_bytes() != bytes.as_slice() {
            complain("the manifest is not canonical".to_string());
        }
        if session_id(manifest.at("session").text()) != id {
            complain("the manifest names another session".to_string());
        }
        if manifest.at("transcript.bytes").number() != snapshot.transcript.len() as u64 {
            complain("the transcript has another size".to_string());
        }
        if manifest.at("transcript.sha256").text() != sha256::hex(&snapshot.transcript) {
            complain("the transcript has another hash".to_string());
        }
        ended = ended.max(manifest.at("ended").number());
        if let Some(current) = current {
            match current
                .get(id)
                .and_then(|snapshots| snapshots.get(&snapshot.id))
            {
                None => complain("the ledger does not call it current".to_string()),
                Some(entries) if !entries.contains(&projection(manifest, &snapshot.id)) => {
                    complain(format!(
                        "no entry is the projection of the manifest: {entries:?}"
                    ));
                }
                Some(_) => {}
            }
        }
    }
    // The bytes of the commit are fixed, but for the name of its tree, which is the one that was read.
    let text = String::from_utf8_lossy(commit);
    let tree = text.lines().next().unwrap_or_default();
    let expected = format!(
        "{tree}\nauthor {WRITER} {ended} +0000\ncommitter {WRITER} {ended} +0000\n\nsession {id}\n"
    );
    if text != expected || !tree.starts_with("tree ") {
        problems.push(format!(
            "the commit of session {id} is\n{text}\nand must be\n{expected}"
        ));
    }
}

/// Every record of a ledger: canonical, at the path of its hash and of its key.
fn check_ledger(files: &Files, problems: &mut Vec<String>) {
    if files.get("format").map(Vec::as_slice) != Some(LEDGER_FORMAT.as_bytes()) {
        problems.push("the ledger has no valid format file".to_string());
    }
    for (path, bytes) in files.iter().filter(|(path, _)| *path != "format") {
        let parts: Vec<&str> = path.split('/').collect();
        let [class, short, key, id] = parts[..] else {
            problems.push(format!("a path of another shape: {path}"));
            continue;
        };
        if key.get(..2) != Some(short) || id != sha256::hex(bytes) {
            problems.push(format!(
                "a record that is not at the path of its key and hash: {path}"
            ));
        }
        let record = String::from_utf8(bytes.clone())
            .map_err(|why| why.to_string())
            .and_then(|text| Json::parse(&text).map(|json| (json.canonical() == text, json)));
        let record = match record {
            Ok((true, record)) => record,
            other => {
                problems.push(format!("{path} is not canonical: {other:?}"));
                continue;
            }
        };
        let is_known = record.at("v").number() == 1;
        let (kind, field) = match class {
            "links" => ("link", "commit"),
            "voids" => ("void", "commit"),
            "sessions" => ("session", "session"),
            "tombstones" => ("tombstone", "session"),
            _ => continue,
        };
        if record.at("t").text() != kind {
            problems.push(format!("{path} holds a record of another type"));
        }
        let named = record.at(field).text();
        if key != named && key != session_id(named) {
            problems.push(format!("{path} holds a record about {named}"));
        }
        if is_known {
            problems.extend(check_keys(kind, &record).map(|why| format!("{path}: {why}")));
        }
    }
}

/// The keys that a record of version 1 must and may have.
fn check_keys(kind: &str, record: &Json) -> Option<String> {
    let (required, optional): (&[&str], &[&str]) = match kind {
        "link" => (
            &["t", "v", "commit", "session", "kind", "evidence", "at"],
            &["origin", "after"],
        ),
        "void" => (&["t", "v", "commit", "session", "at"], &[]),
        "tombstone" => (&["t", "v", "session", "at"], &["snapshot"]),
        _ => (
            &[
                "t",
                "v",
                "session",
                "snapshot",
                "provider",
                "ended",
                "stats",
                "transcript",
                "replaces",
                "scope",
            ],
            &["started", "parent"],
        ),
    };
    let keys = record.keys();
    let missing = required.iter().find(|key| !keys.contains(key));
    let unknown = keys
        .iter()
        .find(|key| !required.contains(key) && !optional.contains(key));
    match (missing, unknown) {
        (Some(key), _) => Some(format!("the key {key} is missing")),
        (_, Some(key)) => Some(format!("the key {key} is unknown")),
        _ => None,
    }
}

/// The SessionEntry of a manifest (FORMATS §3.3): without the title and the prompt, as type `session`, with the
/// snapshot's ID.
fn projection(manifest: &Json, id: &str) -> Json {
    let Json::Object(members) = manifest else {
        panic!("a manifest is an object: {manifest:?}");
    };
    let mut members: Vec<(String, Json)> = members
        .iter()
        .filter(|(name, _)| name != "title" && name != "prompt" && name != "t")
        .cloned()
        .collect();
    members.push(("t".to_string(), Json::Text("session".to_string())));
    members.push(("snapshot".to_string(), Json::Text(id.to_string())));
    members.sort_by(|a, b| a.0.cmp(&b.0));
    Json::Object(members)
}

/// The current snapshots of each session by session ID, with the entries of each (FORMATS §3.3).
fn current_snapshots(ledger: &Files) -> BTreeMap<String, BTreeMap<String, Vec<Json>>> {
    let mut entries: BTreeMap<String, BTreeMap<String, Vec<Json>>> = BTreeMap::new();
    let mut gone: BTreeSet<String> = BTreeSet::new();
    let mut purged: BTreeSet<String> = BTreeSet::new();
    for (path, bytes) in ledger {
        let parts: Vec<&str> = path.split('/').collect();
        let (class, id) = match parts[..] {
            [class @ ("sessions" | "tombstones"), _, id, _] => (class, id),
            _ => continue,
        };
        let Ok(record) = Json::parse(&String::from_utf8_lossy(bytes)) else {
            continue;
        };
        if record.get("v") != Some(&Json::Number("1".to_string())) {
            continue;
        }
        let snapshot = record.get("snapshot").map(|id| id.text().to_string());
        match (class, snapshot) {
            ("sessions", Some(snapshot)) => {
                gone.extend(
                    record
                        .at("replaces")
                        .items()
                        .iter()
                        .map(|id| id.text().to_string()),
                );
                entries
                    .entry(id.to_string())
                    .or_default()
                    .entry(snapshot)
                    .or_default()
                    .push(record);
            }
            ("tombstones", Some(snapshot)) => drop(gone.insert(snapshot)),
            ("tombstones", None) => drop(purged.insert(id.to_string())),
            _ => {}
        }
    }
    entries.retain(|id, _| !purged.contains(id));
    for snapshots in entries.values_mut() {
        snapshots.retain(|id, _| !gone.contains(id));
    }
    entries
}
