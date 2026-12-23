//! The session trees of `docs/spec/vectors/trees.json` through `register_core::session_tree`.

use register_core::ids::{SessionKey, SnapshotId};
use register_core::json::{self, Json, Limits};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::RecordError;
use register_core::session_tree::{Judged, SessionTree, SessionTreeError, SessionTreeProblem};

#[path = "support/trees.rs"]
mod trees;

use trees::{changed_path, usual_files};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/trees.json"
));

/// The cases of one section of the vector file; there is at least one.
fn vectors(section: &str) -> Vec<Json> {
    let limits = Limits {
        max_bytes: VECTORS.len(),
        ..Limits::TRANSCRIPT_LINE
    };
    let file = json::parse(VECTORS.as_bytes(), limits).unwrap();
    let cases = file.get(section).unwrap().as_array().unwrap().to_vec();
    assert!(!cases.is_empty(), "no vectors under {section}");
    cases
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).unwrap().as_str().unwrap()
}

fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).unwrap().as_array().unwrap()
}

fn leaves(entries: &[Json]) -> Vec<Leaf<'_>> {
    entries
        .iter()
        .map(|entry| Leaf {
            path: text(entry, "path"),
            mode: entry.get("mode").map_or(MODE_FILE, |mode| {
                u32::from_str_radix(mode.as_str().unwrap(), 8).unwrap()
            }),
            content: Content::Bytes(text(entry, "text").as_bytes()),
        })
        .collect()
}

fn try_read(case: &Json, key: &str) -> Result<SessionTree, SessionTreeError> {
    let session = SessionKey::new(text(case, "session")).unwrap();
    SessionTree::read(&session, leaves(list(case, key)))
}

fn read(case: &Json, key: &str) -> SessionTree {
    try_read(case, key).unwrap_or_else(|error| panic!("{}: {error}", text(case, "name")))
}

fn ledger(case: &Json) -> Ledger {
    Ledger::read(leaves(list(case, "ledger"))).unwrap()
}

fn ids(value: &Json, key: &str) -> Vec<SnapshotId> {
    let items = list(value, key).iter();
    items
        .map(|item| SnapshotId::new(item.as_str().unwrap()).unwrap())
        .collect()
}

/// The snapshot directories among the entries, sorted.
fn directories(entries: &[Json]) -> Vec<SnapshotId> {
    let manifests = entries.iter().filter_map(|entry| {
        let directory = text(entry, "path").strip_suffix("/manifest")?;
        SnapshotId::new(directory.strip_prefix("snapshots/")?)
    });
    manifests.collect()
}

// REQ-STORE-002, REQ-CAPTURE-005, REQ-PRIV-002
#[test]
fn every_valid_tree_is_read_and_judged_as_stated() {
    for case in vectors("session_trees") {
        let name = text(&case, "name");
        let tree = read(&case, "entries");
        assert_eq!(tree.session().as_str(), text(&case, "session"), "{name}");
        let held = directories(list(&case, "entries"));
        assert_eq!(tree.snapshots(), held.iter().collect::<Vec<_>>(), "{name}");
        for id in &held {
            assert_eq!(tree.manifest(id).unwrap().snapshot_id(), id, "{name}");
        }
        let expect = case.get("expect").unwrap();
        let expected = Judged {
            used: ids(expect, "used"),
            mismatched: ids(expect, "mismatched"),
            ignored: ids(expect, "ignored"),
        };
        assert_eq!(tree.judge(&ledger(&case)), expected, "{name}");
    }
}

/// Where each invalid tree is refused, by the start and the end of the path, and why, so that none is refused by
/// accident.
fn refusal(name: &str) -> Option<(&'static str, &'static str, SessionTreeProblem)> {
    use SessionTreeProblem::*;
    let (snapshots, manifest, transcript) = ("snapshots/", "/manifest", "/transcript");
    Some(match name {
        "no format file" => ("format", "", NoFormat),
        "the ledger's format" => ("format", "", BadFormat),
        "a manifest without its transcript" => (snapshots, transcript, NoTranscript),
        "a transcript without its manifest" => (snapshots, manifest, NoManifest),
        "a transcript one byte shorter than its manifest says" => (snapshots, transcript, Size),
        "a transcript of the same size and other content" => (snapshots, transcript, Hash),
        "a manifest under another snapshot ID" => (snapshots, manifest, NotItsId),
        "a manifest that is a session entry" => {
            (snapshots, manifest, Manifest(RecordError::UnknownType))
        }
        "a third file in a snapshot" => (snapshots, "/notes", Shape),
        "a file beside the snapshots" => ("snapshots/readme", "", Shape),
        "a file at the top" => ("extra", "", Shape),
        "a directory level too many" => (snapshots, "/transcript/part", Shape),
        "a snapshot of another session" => (snapshots, manifest, OtherSession),
        "an executable transcript" => (snapshots, transcript, Mode),
        _ => return None,
    })
}

// REQ-LEDGER-003, REQ-NFR-008
#[test]
fn every_invalid_tree_is_refused_for_its_own_reason() {
    let cases = vectors("invalid_session_trees");
    let trees = cases.iter().map(|case| leaves(list(case, "entries")));
    let trees: Vec<Vec<Leaf<'_>>> = trees.collect();
    let valid = usual_files(&trees);
    let session = SessionKey::new(text(&cases[0], "session")).unwrap();
    let tree = SessionTree::read(&session, valid.iter().copied()).unwrap();
    assert_eq!(tree.snapshots().len(), 2);
    for (case, tree) in cases.iter().zip(&trees) {
        let name = text(case, "name");
        let SessionTreeError { path, problem } = try_read(case, "entries").expect_err(name);
        let place = if name == "a manifest that is not canonical" {
            let is_expected = matches!(
                problem,
                SessionTreeProblem::Manifest(RecordError::NotCanonical(_))
            );
            assert!(is_expected, "{name}: {problem:?}");
            ("snapshots/", "/manifest")
        } else {
            let (start, end, expected) =
                refusal(name).unwrap_or_else(|| panic!("no reason for: {name}"));
            assert_eq!(problem, expected, "{name}");
            (start, end)
        };
        assert_eq!(path, changed_path(&valid, tree, place, name), "{name}");
    }
}

/// The files that a merge leaves, sorted by path: the format and each kept snapshot from its side.
fn merged_files<'a>(
    kept: &[(SnapshotId, bool)],
    ours: &'a Json,
    theirs: &'a Json,
) -> Vec<Leaf<'a>> {
    let format = leaves(ours.as_array().unwrap()).into_iter();
    let mut files: Vec<Leaf<'a>> = format.filter(|leaf| leaf.path == "format").collect();
    for (id, is_theirs) in kept {
        let side = if *is_theirs { theirs } else { ours };
        let directory = format!("snapshots/{}/", id.as_str());
        let side = leaves(side.as_array().unwrap()).into_iter();
        files.extend(side.filter(|leaf| leaf.path.starts_with(&directory)));
    }
    files.sort_by_key(|leaf| leaf.path);
    files
}

// REQ-CAPTURE-005, REQ-PRIV-002, REQ-STORE-002
#[test]
fn every_merge_keeps_the_stated_snapshots_in_both_orders() {
    for case in vectors("session_merges") {
        let name = text(&case, "name");
        let ledger = ledger(&case);
        // `null` when nothing is left, and the ref is deleted.
        let expected = match case.get("result").unwrap() {
            Json::Null => None,
            Json::Array(entries) => Some((read(&case, "result"), leaves(entries))),
            other => panic!("{name}: the result is neither null nor a tree but {other:?}"),
        };
        for [ours, theirs] in [["ours", "theirs"], ["theirs", "ours"]] {
            let (our_tree, their_tree) = (read(&case, ours), read(&case, theirs));
            let kept = our_tree.merge(&their_tree, &ledger);
            let Some((tree, files)) = &expected else {
                assert_eq!(kept, [], "{name}");
                continue;
            };
            assert!(!kept.is_empty(), "{name}");
            let ids: Vec<&SnapshotId> = kept.iter().map(|(id, _)| id).collect();
            assert_eq!(ids, tree.snapshots(), "{name}");
            for (id, is_theirs) in &kept {
                // From ours when both have it.
                assert_eq!(*is_theirs, our_tree.manifest(id).is_none(), "{name}");
                let side = if *is_theirs { &their_tree } else { &our_tree };
                assert_eq!(side.manifest(id), tree.manifest(id), "{name}");
            }
            // Transcripts too, which a `SessionTree` does not hold.
            let sides = [ours, theirs].map(|side| case.get(side).unwrap());
            let merged = merged_files(&kept, sides[0], sides[1]);
            assert_eq!(&merged, files, "{name}");
        }
    }
}

// REQ-STORE-002
#[test]
fn every_commit_has_the_stated_bytes() {
    for case in vectors("session_commits") {
        let commit = read(&case, "entries").commit(text(&case, "tree")).unwrap();
        let commit = String::from_utf8(commit).unwrap();
        assert_eq!(commit, text(&case, "commit"), "{}", text(&case, "name"));
    }
}
