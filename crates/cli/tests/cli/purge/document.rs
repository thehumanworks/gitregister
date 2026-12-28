//! What the document of a `sync` says of a deletion that waited (FORMATS section 8, `sync`).

use super::traces::second_remote;
use super::*;

/// The tombstones and the paths that a remote of a document got, and the refs that were changed.
fn sent(remote: &Json) -> (u64, Vec<String>, Vec<(String, String)>) {
    let records = remote.get("records").unwrap();
    let paths = list(records, "paths").into_iter();
    let paths = paths.map(|path| path.as_str().unwrap().to_string());
    let refs = list(remote, "refs").into_iter();
    let refs = refs.map(|one| {
        (
            text(one.get("session").unwrap(), "key"),
            text(&one, "action"),
        )
    });
    (
        number(records, "tombstones"),
        paths.collect(),
        refs.collect(),
    )
}

// REQ-SYNC-004, REQ-PRIV-002: the run publishes the tombstone and deletes the ref, whether anything is shared with the remote
// or not. The document says both, as the text does.
#[test]
fn the_document_says_what_a_deletion_that_waited_did() {
    for is_shared in [true, false] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.a;
        let second = second_remote(&two, one, is_shared);
        let away = format!("{second}.away");
        fs::rename(&second, &away).unwrap();
        two.purge(one, 2);
        fs::rename(&away, &second).unwrap();
        let saved = [
            (one.register(), one.dir.at("saved")),
            (second.clone(), one.dir.at("saved.git")),
        ];
        for (from, to) in &saved {
            crate::copy(from, to);
        }
        let run = two.run(one, &["sync", "alpha"]);
        assert!(
            run.status == 0 && run.out.contains("deletion of codex:1: done"),
            "{run:?}"
        );
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let ran = two.run(one, &["sync", "alpha", "--json"]);
        assert_eq!(ran.status, 0, "{ran:?}");
        let remote = about(&ran, "alpha");
        let published = if is_shared { "done" } else { "not shared" };
        assert_eq!(text(&remote, "published"), published);
        let (tombstones, paths, refs) = sent(&remote);
        assert_eq!((tombstones, paths.len()), (1, 1), "{ran:?}");
        assert!(paths[0].starts_with("tombstones/"));
        assert_eq!(refs, [(SESSION.to_string(), "deleted".to_string())]);
        // Nothing is left for the next one to say.
        let ran = two.run(one, &["sync", "alpha", "--json"]);
        let remote = about(&ran, "alpha");
        assert_eq!(sent(&remote), (0, vec![], vec![]));
        assert_ne!(text(&remote, "published"), "done");
    }
}
