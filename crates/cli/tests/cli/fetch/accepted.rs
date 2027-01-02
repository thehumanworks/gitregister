//! What a merge brings and takes away beside links: newer records, tombstones, entries that disagree, and a history that
//! the user takes as the new start.

use register_cli::sync::receive::{Asked, By, Outcome, Received, receive};
use register_core::event::RemoteName;
use register_core::plan::{Snapshot, StorePlan};
use register_host::{Applied, Limits, Locked, Store};
use register_kernel::names::session_ref;

use super::*;
use crate::make::{adding, entry, manifest, redacted, session, snapshot, tombstone};
use crate::plant::record_path;
use crate::real;

/// Puts sessions with these snapshots into the store here, each with its entry.
fn hold(pair: &Pair, sessions: &[(u64, &[(u64, &str)])]) {
    let (mut host, layout) = (real(&pair.here.code), pair.here.layout());
    host.ensure_store().unwrap();
    let texts: Vec<Vec<_>> = sessions
        .iter()
        .map(|(_, snapshots)| snapshots.iter().map(|(_, text)| redacted(text)).collect())
        .collect();
    let mut records = Vec::new();
    let mut all: Vec<(SessionKey, Vec<Snapshot<'_>>)> = Vec::new();
    for ((number, snapshots), texts) in sessions.iter().zip(&texts) {
        let of = session(*number);
        let snapshots = snapshots.iter().zip(texts);
        let snapshots: Vec<Snapshot<'_>> = snapshots
            .map(|((seconds, _), text)| snapshot(&of, *seconds, text))
            .collect();
        records.extend(snapshots.iter().map(|one| entry(&one.manifest)));
        all.push((of, snapshots));
    }
    let mut store = Store::new(&mut host, &layout, Limits::default());
    let mut plan: StorePlan<'_> = adding(store.ledger_head().unwrap(), records);
    for (of, snapshots) in all {
        plan.replace_session(&of, None, snapshots).unwrap();
    }
    let applied = store.apply(&plan, Locked::Unsupported);
    assert!(matches!(applied, Ok(Applied::Done(_))), "{applied:?}");
}

/// The ID of the snapshot that `hold` makes of this.
fn id(number: u64, seconds: u64, text: &str) -> register_core::ids::SnapshotId {
    let manifest = manifest(&session(number), seconds, text.as_bytes());
    manifest.snapshot_id().clone()
}

/// The paths in the tree of a session here, or none without a ref.
fn tree(pair: &Pair, number: u64) -> Option<String> {
    let name = session_ref(session(number).id().as_str()).unwrap();
    let refs = git(pair.here.store(), &["for-each-ref", &name]);
    let is_there = !refs.is_empty();
    is_there.then(|| git(pair.here.store(), &["ls-tree", "-r", "--name-only", &name]))
}

// REQ-LEDGER-002, REQ-SYNC-006: records that only a newer version understands come too, and are counted.
#[test]
fn records_of_a_newer_format_are_merged_and_counted() {
    let pair = Pair::new("sha1");
    let commit = crate::make::commit(5);
    let newer = format!(
        "{{\"commit\":\"{}\",\"new\":1,\"t\":\"link\",\"v\":2}}",
        commit.as_str()
    );
    let mut all = files(&[link(1, 1, 0)]);
    all.push(file(
        record_path("links", commit.as_str(), newer.as_bytes()),
        &newer,
    ));
    pair.publish(None, &all);
    let one = pair.fetch(0);
    assert_eq!(
        (text(&one, "fetched"), arrived(&one)),
        ("merged".into(), [1, 0, 0, 0, 1, 0, 0])
    );
    assert_eq!(pair.records().unknown_format(), 1);
}

// REQ-SYNC-006, REQ-PRIV-003: what somebody purged or scrubbed elsewhere goes here too, and nothing else does.
#[test]
fn tombstones_remove_what_they_name() {
    for format in ["sha1", "sha256"] {
        let pair = Pair::new(format);
        // Two sessions with two current snapshots each: neither has the other in it.
        hold(
            &pair,
            &[
                (1, &[(0, "one"), (10, "two")]),
                (2, &[(0, "one"), (10, "two")]),
                (3, &[(0, "one")]),
            ],
        );
        let before = tree(&pair, 3);
        let (gone, stays) = (id(2, 0, "one"), id(2, 10, "two"));
        let all = [
            tombstone(1, None),
            tombstone(2, Some(gone.clone())),
            tombstone(9, None),
        ];
        pair.share(None, &all);
        let ran = pair.here.run(&["fetch", "origin"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let lines: Vec<&str> = ran.out.lines().skip(1).collect();
        let expected = [
            "  arrived: 3 tombstones",
            "  removed here: 3 transcripts, purged or scrubbed by others",
        ];
        assert_eq!(lines, expected);
        assert_eq!(tree(&pair, 1), None);
        let left = tree(&pair, 2).unwrap();
        assert!(
            left.contains(stays.as_str()) && !left.contains(gone.as_str()),
            "{left}"
        );
        assert_eq!(tree(&pair, 3), before);
        assert_eq!(arrived(&pair.fetch(0)), [0; 7]);
        let verified = pair.here.run(&["verify", "--full"]);
        assert_eq!(verified.status, 0, "{}", verified.out);
    }
}

/// A transcript of a session that is captured in two places, with this many prompts more than at the start.
fn grown(prompts: u64) -> String {
    let start = crate::recorded::transcript("codex:1", "x", 1);
    let more = (0..prompts).map(|number| {
        let at = 1_790_700_000 + number;
        format!("{{\"kind\":\"prompt\",\"at\":{at},\"text\":\"Again.\"}}\n")
    });
    start + &more.collect::<String>()
}

/// A pair whose clone captured the start of a session, and somebody else who captured that and then more of it.
fn captured_twice() -> (Pair, Fixture) {
    let (pair, there) = (Pair::new("sha1"), Fixture::with_store("sha1"));
    there.imported(&grown(0));
    pair.here.imported(&grown(0));
    assert_eq!(there.snapshots("codex:1"), pair.here.snapshots("codex:1"));
    there.imported(&grown(1));
    (pair, there)
}

/// The files of the ledger of a fixture with one more record.
fn files_with(there: &Fixture, more: Option<Record>) -> Vec<File> {
    let ledger = there.ledger();
    let records = ledger.records_under("");
    let records = records.map(|(path, one)| file(path, one.bytes()));
    let more = more.map(|record| file(record.path(), record.encode()));
    let all = [ledger_format()].into_iter().chain(records).chain(more);
    all.collect()
}

// REQ-SYNC-006, FORMATS section 3.3: somebody captured more of a session. The transcript here is older then, and it stays:
// this clone may be the only place that has it. Only a tombstone removes it.
#[test]
fn a_transcript_that_was_replaced_elsewhere_is_kept() {
    let (pair, there) = captured_twice();
    let old = pair.here.snapshots("codex:1")[0].clone();
    let session_refs = || {
        let refs = ["for-each-ref", "refs/register/sessions"];
        git(pair.here.store(), &refs)
    };
    let before = (session_refs(), tree(&pair, 1));
    assert!(before.1.as_ref().unwrap().contains(old.as_str()));
    let first = pair.publish(None, &files_with(&there, None));
    let ran = pair.here.run(&["fetch", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let lines: Vec<&str> = ran.out.lines().skip(1).collect();
    let expected = [
        "  arrived: 1 session record",
        "  kept here: 1 transcript of an older state than what arrived; 'gitregister transcript <session> --fetch' asks for the newer state",
    ];
    assert_eq!(lines, expected);
    assert_eq!(
        pair.here.snapshots("codex:1"),
        there.snapshots("codex:1"),
        "another one is current now"
    );
    assert_eq!((session_refs(), tree(&pair, 1)), before);
    // It is said once.
    assert_eq!(arrived(&pair.fetch(0)), [0; 7]);
    assert_eq!((session_refs(), tree(&pair, 1)), before);

    let gone = crate::recorded::tombstone("codex:1", Some(&old));
    pair.publish(Some(&first), &files_with(&there, Some(gone)));
    assert_eq!(arrived(&pair.fetch(0)), [0, 0, 0, 1, 0, 1, 0]);
    assert_eq!(tree(&pair, 1), None);
}

// REQ-SYNC-006, REQ-CAPTURE-005: the older transcript is kept until the session is captured further here. Then its tree has
// what is current.
#[test]
fn an_older_transcript_goes_with_the_next_capture() {
    let (pair, there) = captured_twice();
    let old = pair.here.snapshots("codex:1")[0].clone();
    pair.publish(None, &files_with(&there, None));
    assert_eq!(arrived(&pair.fetch(0)), [0, 1, 0, 0, 0, 0, 1]);
    pair.here.imported(&grown(2));
    let left = tree(&pair, 1).unwrap();
    assert!(!left.contains(old.as_str()), "{left}");
    let verified = pair.here.run(&["verify", "--full"]);
    assert_eq!(verified.status, 0, "{}", verified.out);
}

// REQ-LEDGER-002, FORMATS section 3.3: a second, different entry for a snapshot does not stop the merge, and is said.
#[test]
fn entries_that_disagree_are_merged_and_said() {
    let pair = Pair::new("sha1");
    hold(&pair, &[(1, &[(0, "one")])]);
    // The same snapshot, whose entry states other numbers.
    let one = entry(&manifest(&session(1), 0, b"one"));
    let bytes = String::from_utf8(one.encode().to_vec()).unwrap();
    let other = bytes.replace("\"prompts\":1", "\"prompts\":2");
    assert_ne!(other, bytes);
    let directory = one.path().rsplit_once('/').unwrap().0;
    let (class, rest) = directory.split_once('/').unwrap();
    let key = rest.rsplit_once('/').unwrap().1;
    let record = file(record_path(class, key, other.as_bytes()), &other);
    pair.publish(None, &[ledger_format(), record]);
    let ran = pair.here.run(&["fetch", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let says = "different entries for one state of codex:1 (";
    assert!(
        ran.out.contains(says) && ran.out.contains("'gitregister verify'"),
        "{}",
        ran.out
    );
    // Said once: the next one brings nothing new.
    assert!(!pair.here.ok(&["fetch"]).contains(says));
}

fn accept(pair: &Pair) -> Received {
    let asked = Asked {
        by: By::OtherCommand,
        accept: true,
        with_heads: true,
        with_sessions: false,
        is_dry: false,
        limits: Limits::default(),
        program: "gitregister",
        before: None,
    };
    let origin = RemoteName::new("origin").unwrap();
    let layout = pair.here.layout();
    receive(
        &mut &mut Disturbed::new(&pair.here.code),
        &layout,
        &origin,
        &asked,
    )
}

// REQ-LEDGER-005: the user takes a replaced or a missing history as the new start, and what was here stays. A damaged note
// is written anew. (The option of the command is a matter of `sync`.)
#[test]
fn a_replaced_or_missing_history_can_be_accepted() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    pair.fetch(0);
    let other = pair.share(None, &[link(2, 1, 0)]);
    assert_eq!(text(&pair.fetch(2), "fetched"), "replaced");
    let received = accept(&pair);
    assert_eq!(received.outcome, Outcome::Merged);
    assert!(received.is_done());
    // What the publishing half goes on from.
    let merge = received.merge.unwrap();
    assert_eq!((merge.theirs.len(), merge.merged.len()), (1, 2));
    let main = git(&pair.remote, &["rev-parse", "main"]);
    assert_eq!(received.seen.heads(), [CommitId::new(main.trim()).unwrap()]);
    assert_eq!(
        (pair.kept(), pair.trusted()),
        (Some(other.clone()), Some(other.clone()))
    );
    assert_eq!((pair.records().len(), pair.error()), (2, None));
    // With nothing to accept it is a plain one.
    assert_eq!(accept(&pair).outcome, Outcome::Unchanged);

    std::fs::write(pair.trusted_path(), "x").unwrap();
    assert_eq!(accept(&pair).outcome, Outcome::Merged);
    assert_eq!(pair.trusted(), Some(other));

    // What breaks a rule is not accepted either.
    pair.publish(None, &[file("format", "other\n")]);
    let state = pair.left().0;
    assert_eq!(accept(&pair).outcome, Outcome::Invalid);
    assert_eq!(pair.left().0, state);

    git(&pair.remote, &["update-ref", "-d", LEDGER_REF]);
    assert_eq!(text(&pair.fetch(2), "fetched"), "missing");
    assert_eq!(accept(&pair).outcome, Outcome::NoLedger);
    assert_eq!(
        (pair.kept(), pair.trusted(), pair.error()),
        (None, None, None)
    );
    assert_eq!(pair.records().len(), 2);
    assert_eq!(text(&pair.fetch(0), "fetched"), "no ledger");
    // And the next ledger there is a first one.
    pair.share(None, &[link(3, 1, 0)]);
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
}
