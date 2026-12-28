//! `purge` between two clones that share a remote, with the built binary and real Git.

use std::path::{Path, PathBuf};

use e2e::{Format, Repo, Sandbox, Transcript, text};

const SESSION: &str = "my-agent:run_1";
const OTHER: &str = "my-agent:run_2";
const MARKER: &str = "zorblax";
const KEPT: &str = "quagga";

/// Records a session with `word` in its first prompt, its answer and a tool call, and links it to the last commit.
fn record(sandbox: &Sandbox, repo: &Repo, native: &str, word: &str) {
    let transcript = Transcript::new("my-agent", native)
        .cwd(&repo.dir)
        .prompt(&format!("Look for the {word}"))
        .shell(&format!("grep {word} ."), &format!("no {word}"))
        .response(&format!("There is no {word}"));
    let file = transcript.save(&sandbox.path(&format!("{native}.jsonl")));
    repo.register(&["import", &file]).ok();
    repo.register(&["link", "HEAD", &transcript.key()]).ok();
}

fn files_below(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        match entry.file_type().unwrap().is_dir() {
            true => files_below(&entry.path(), found),
            false => found.push(entry.path()),
        }
    }
}

/// The files of a repository, its `.git` included, whose bytes have the word.
fn files_with(repo: &Repo, word: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    files_below(&repo.dir, &mut files);
    files.retain(|path| {
        let bytes = std::fs::read(path).unwrap();
        bytes
            .windows(word.len())
            .any(|part| part == word.as_bytes())
    });
    files
}

/// Whether anything that a ref of the remote leads to has the word.
fn is_reached(remote: &Repo, word: &str) -> bool {
    let objects = remote.git(&["rev-list", "--objects", "--all"]);
    objects.lines().any(|line| {
        let id = line.split(' ').next().unwrap();
        let kind = remote.git(&["cat-file", "-t", id]);
        kind.trim() == "blob" && remote.git(&["cat-file", "blob", id]).contains(word)
    })
}

// REQ-PRIV-002: a person would believe that a transcript is gone while a clone, or the remote, still gives it to everybody.
#[test]
fn a_purged_session_leaves_both_clones_and_the_remote() {
    let sandbox = Sandbox::new();
    let first = sandbox.registered("first");
    let remote = sandbox.bare("remote.git", Format::Sha1);
    first.git(&["remote", "add", "origin", text(&remote.dir)]);
    first.git(&["push", "-q", "origin", "main"]);
    let second = sandbox.clone_of(&remote, "second", &[]);
    second.register(&["init"]).ok();
    record(&sandbox, &first, "run_1", MARKER);
    // The other clone has recorded that session too.
    record(&sandbox, &second, "run_1", MARKER);
    record(&sandbox, &first, "run_2", KEPT);
    for repo in [&first, &second] {
        repo.register(&["share", "origin", "all"]).ok();
        repo.register(&["sync"]).ok();
        // Or the rest would show nothing.
        assert!(!repo.store().find(MARKER).is_empty());
    }
    assert!(is_reached(&remote, MARKER));

    first.register(&["purge", SESSION]).ok().hides(MARKER);
    first.register(&["sync"]).ok();
    second.register(&["fetch"]).ok();

    for repo in [&first, &second] {
        let store = repo.store();
        assert_eq!(store.find(MARKER), [""; 0]);
        store.assert_sound();
        assert_eq!(store.records("tombstones").len(), 1);
        assert_eq!(store.leftovers(), [""; 0]);
        // Everybody can still see that there was one.
        repo.register(&["show", "HEAD"])
            .ok()
            .hides(MARKER)
            .says(SESSION)
            .says("purged");
    }
    for repo in [&first, &second, &remote] {
        assert_eq!(files_with(repo, MARKER), Vec::<PathBuf>::new());
    }
    assert!(!is_reached(&remote, MARKER) && is_reached(&remote, KEPT));
    assert!(!first.store().find(KEPT).is_empty());
    first.register(&["show", "HEAD"]).says(OTHER);
}
