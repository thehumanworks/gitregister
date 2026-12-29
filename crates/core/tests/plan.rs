//! What a plan writes, byte for byte: the stream for `git fast-import` and the transaction for `git update-ref`. The
//! tests of the shell crate give the same texts to Git.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::hashed::Hashed;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::json::{self, Json, Limits};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::plan::{
    BlobId, Decision, Draft, Moves, PlanError, Refs, Run, Snapshot, StorePlan, TempRef, Transcript,
    Word, Written, delete_temporary,
};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Manifest, Provider, Record, Scope, SessionBody, SessionParts,
    Stats, StatsParts, TranscriptInfo, Void,
};
use register_core::session_tree::{MAX_SNAPSHOTS, SessionTree, SessionTreeProblem};
use register_kernel::names::{LEDGER_FORMAT, SESSION_FORMAT};
use register_kernel::redact;
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const AT: u64 = 1_766_430_000;

fn id(digit: char) -> CommitId {
    CommitId::new(&String::from(digit).repeat(40)).unwrap()
}

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn run() -> Run {
    Run::new(12, 34, 5)
}

fn redacted(text: &str) -> Hashed {
    Hashed::new(redact::replace(text, &[]).unwrap())
}

fn link(commit: char, seconds: u64) -> Record {
    let evidence = vec![Evidence::ToolCommit];
    let link = Link::new(
        id(commit),
        key("codex:a"),
        LinkKind::Agent,
        evidence,
        None,
        vec![],
        at(seconds),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn void(commit: char) -> Record {
    Record::new(Body::Void(Void::new(id(commit), key("codex:a"), at(AT)))).unwrap()
}

fn manifest(session: &str, ended: u64, transcript: &str) -> Manifest {
    replacing(session, ended, transcript, vec![])
}

fn replacing(session: &str, ended: u64, transcript: &str, replaces: Vec<SnapshotId>) -> Manifest {
    let session = key(session);
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let bytes = transcript.as_bytes();
    let info = TranscriptInfo::new(bytes.len() as u64, "x", &hex_digest(bytes));
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        parent: None,
        started: None,
        ended: at(ended),
        stats: Stats::new(counts).unwrap(),
        transcript: info.unwrap(),
        replaces,
        scope: Scope::Repo,
    });
    Manifest::new(body.unwrap(), None).unwrap()
}

fn new_snapshot<'a>(session: &str, ended: u64, transcript: &'a Hashed) -> Snapshot<'a> {
    Snapshot {
        manifest: manifest(session, ended, transcript.text().as_str()),
        transcript: Transcript::Hashed(transcript),
    }
}

/// The text of a stream, which holds only text here.
fn stream(plan: &StorePlan<'_>, present: &[&str]) -> Option<String> {
    let present: BTreeSet<&str> = present.iter().copied().collect();
    let import = plan.import(run(), &present);
    let bytes = import.stream()?.to_vec();
    Some(String::from_utf8(bytes).unwrap())
}

/// The plan after Git gave its commits these IDs.
fn written<'p>(plan: &'p StorePlan<'p>, present: &[&str], ids: &[CommitId]) -> Written<'p> {
    let present: BTreeSet<&str> = present.iter().copied().collect();
    let printed: String = ids.iter().map(|id| format!("{}\n", id.as_str())).collect();
    let import = plan.import(run(), &present);
    import.written(printed.as_bytes()).unwrap()
}

fn refs(ledger: Option<CommitId>, sessions: &[(&str, CommitId)]) -> Refs {
    let sessions = sessions.iter();
    let sessions = sessions.map(|(session, commit)| (key(session).id().clone(), commit.clone()));
    Refs {
        ledger,
        sessions: sessions.collect(),
        ..Refs::default()
    }
}

/// The parts of a transaction.
fn transaction(decision: Decision) -> (String, Moves) {
    match decision {
        Decision::Transaction {
            first: None,
            input,
            moves,
        } => (String::from_utf8(input).unwrap(), moves),
        other => panic!("no transaction but {other:?}"),
    }
}

/// Each input goes to its own Git. Concatenating them would rely on one Git
/// continuing to read its input after a failed transaction.
fn pair(decision: Decision) -> (String, String, Moves) {
    match decision {
        Decision::Transaction {
            first: Some(first),
            input,
            moves,
        } => (
            String::from_utf8(first).unwrap(),
            String::from_utf8(input).unwrap(),
            moves,
        ),
        other => panic!("no pair of transactions but {other:?}"),
    }
}

fn session_name(session: &str) -> String {
    let id = key(session).id().as_str().to_string();
    format!("refs/register/sessions/{}/{id}", &id[..2])
}

// REQ-LEDGER-001, REQ-STORE-006: only the new records are in the stream, each at the path of its hash.
#[test]
fn records_are_added_to_their_parent_and_nothing_else_is_said() {
    let (one, two) = (link('a', AT), void('b'));
    let records = vec![two.clone(), one.clone(), two.clone()];
    let plan = StorePlan::records(Some(id('1')), at(AT + 9), Word::Records, records);
    let text = |record: &Record| String::from_utf8(record.encode().to_vec()).unwrap();
    let expected = format!(
        "feature done
commit refs/register/tmp/12-34-5/ledger
mark :1
author gitregister <gitregister@localhost> 1766430009 +0000
committer gitregister <gitregister@localhost> 1766430009 +0000
data 8
records

from {parent}
M 100644 inline {one_path}
data {one_size}
{one_text}
M 100644 inline {two_path}
data {two_size}
{two_text}
get-mark :1
done
",
        parent = "1".repeat(40),
        one_path = one.path(),
        one_size = one.encode().len(),
        one_text = text(&one),
        two_path = two.path(),
        two_size = two.encode().len(),
        two_text = text(&two),
    );
    assert_eq!(stream(&plan, &[]).unwrap(), expected);
    assert!(one.path().ends_with(&hex_digest(one.encode())));

    let import = plan.import(run(), &BTreeSet::new());
    assert_eq!(import.written(b"").map(drop), None);
    let done = written(&plan, &[], &[id('2')]);
    assert_eq!(done.added(), [one.path(), two.path()]);
    assert_eq!(done.ledger_commit(), Some(&id('2')));
    assert_eq!(plan.base(), Some(&id('1')));
    assert_eq!(plan.merged(), None);
}

// REQ-STORE-007: a record that the ledger has is not written again.
#[test]
fn records_that_are_present_are_left_out() {
    let (one, two) = (link('a', AT), void('b'));
    let records = [one.clone(), two.clone()];
    let plan = StorePlan::records(Some(id('1')), at(AT), Word::Records, records);
    let text = stream(&plan, &[one.path()]).unwrap();
    assert!(!text.contains(one.path()) && text.contains(two.path()));
    assert_eq!(
        written(&plan, &[one.path()], &[id('2')]).added(),
        [two.path()]
    );
    assert_eq!(stream(&plan, &[one.path(), two.path()]), None);
    let all = written(&plan, &[one.path(), two.path()], &[]);
    assert_eq!(all.added(), [""; 0]);
    assert_eq!(all.ledger_commit(), None);
}

// REQ-STORE-002
#[test]
fn the_first_ledger_has_the_format_and_no_parent() {
    let record = link('a', AT);
    for (word, line) in [
        (Word::Records, "\ndata 8\nrecords\n\n"),
        (Word::Purge, "\ndata 6\npurge\n\n"),
        (Word::Scrub, "\ndata 6\nscrub\n\n"),
    ] {
        let plan = StorePlan::records(None, at(AT), word, [record.clone()]);
        let text = stream(&plan, &[]).unwrap();
        let format = "M 100644 inline format\ndata 21\ngitregister-ledger 1\n\nM 100644 inline ";
        assert!(text.contains(&format!("{line}{format}links/")), "{text}");
        assert!(!text.contains("\nfrom ") && !text.contains("\nmerge "));
    }
}

/// A ledger with a link and a record of a newer version.
fn their_ledger() -> (Ledger, String, String) {
    let newer = format!(
        r#"{{"commit":"{}","more":1,"t":"link","v":2}}"#,
        "c".repeat(40)
    );
    let path = format!(
        "links/cc/{}/{}",
        "c".repeat(40),
        hex_digest(newer.as_bytes())
    );
    let known = link('a', AT);
    let leaf = |path, bytes| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    };
    let ledger = Ledger::read([
        leaf("format", LEDGER_FORMAT),
        leaf(known.path(), known.encode()),
        leaf(&path, newer.as_bytes()),
    ]);
    (ledger.unwrap(), path, newer)
}

// REQ-LEDGER-001, REQ-NFR-007: records of unknown format are merged byte for byte.
#[test]
fn a_merge_has_two_parents_and_adds_what_is_new() {
    let (theirs, path, newer) = their_ledger();
    let plan = StorePlan::merge(Some(id('1')), at(AT), id('2'), &theirs);
    assert_eq!(plan.merged(), Some(&id('2')));
    let paths: Vec<&str> = plan.files().map(|(path, _)| path).collect();
    assert_eq!(paths, [link('a', AT).path(), &path]);
    let expected = format!(
        "feature done
commit refs/register/tmp/12-34-5/ledger
mark :1
author gitregister <gitregister@localhost> 1766430000 +0000
committer gitregister <gitregister@localhost> 1766430000 +0000
data 6
merge

from {}
merge {}
M 100644 inline {path}
data {}
{newer}
get-mark :1
done
",
        "1".repeat(40),
        "2".repeat(40),
        newer.len()
    );
    assert_eq!(stream(&plan, &[link('a', AT).path()]).unwrap(), expected);
}

// REQ-LEDGER-002: with nothing of its own a clone has exactly the other ledger.
#[test]
fn a_merge_without_a_ledger_takes_the_other_one() {
    let (theirs, ..) = their_ledger();
    let plan = StorePlan::merge(None, at(AT), id('2'), &theirs);
    assert_eq!(stream(&plan, &[]), None);
    let (input, moves) = transaction(written(&plan, &[], &[]).decide(&Refs::default()));
    let expected = format!(
        "start\ncreate refs/register/ledger {}\ncommit\n",
        id('2').as_str()
    );
    assert_eq!(input, expected);
    assert_eq!(moves.ledger, Some(id('2')));

    let empty = Ledger::new();
    let plan = StorePlan::merge(None, at(AT), id('2'), &empty);
    assert!(plan.is_empty());
    let nothing = written(&plan, &[], &[]).decide(&Refs::default());
    assert_eq!(nothing, Decision::Nothing);
}

// REQ-STORE-002, REQ-REDACT-001
#[test]
fn a_session_is_one_commit_without_a_parent() {
    let (old, new) = (
        manifest("codex:a", AT + 7, "old"),
        redacted("new\ndone\nD format\n"),
    );
    let blob = BlobId::new(&"b".repeat(40)).unwrap();
    let snapshots = vec![
        Snapshot {
            manifest: old.clone(),
            transcript: Transcript::Kept(blob),
        },
        new_snapshot("codex:a", AT, &new),
    ];
    let new_manifest = manifest("codex:a", AT, new.text().as_str());
    let mut plan = StorePlan::records(Some(id('1')), at(AT), Word::Records, []);
    assert!(plan.is_empty());
    plan.replace_session(&key("codex:a"), Some(id('3')), snapshots)
        .unwrap();
    assert!(!plan.is_empty());
    let session = key("codex:a").id().as_str().to_string();
    let expected = format!(
        "feature done
commit refs/register/tmp/12-34-5/{session}
mark :1
author gitregister <gitregister@localhost> 1766430007 +0000
committer gitregister <gitregister@localhost> 1766430007 +0000
data 73
session {session}

M 100644 inline format
data 22
gitregister-session 1

M 100644 inline snapshots/{old_id}/manifest
data {old_size}
{old_text}
M 100644 {blob} snapshots/{old_id}/transcript
M 100644 inline snapshots/{new_id}/manifest
data {new_size}
{new_text}
M 100644 inline snapshots/{new_id}/transcript
data 18
new
done
D format

get-mark :1
done
",
        blob = "b".repeat(40),
        old_id = old.snapshot_id().as_str(),
        old_size = old.encode().len(),
        old_text = String::from_utf8(old.encode().to_vec()).unwrap(),
        new_id = new_manifest.snapshot_id().as_str(),
        new_size = new_manifest.encode().len(),
        new_text = String::from_utf8(new_manifest.encode().to_vec()).unwrap(),
    );
    assert_eq!(stream(&plan, &[]).unwrap(), expected);
    assert_eq!(written(&plan, &[], &[id('4')]).ledger_commit(), None);
    let of_plan: Vec<(&SessionId, &str)> = plan.session_refs().collect();
    let name = session_name("codex:a");
    assert_eq!(of_plan, [(key("codex:a").id(), name.as_str())]);
}

// REQ-STORE-002: the author, the committer and the message are those of the vectors.
#[test]
fn a_session_commit_says_what_the_vectors_say() {
    const VECTORS: &str = include_str!("../../../docs/spec/vectors/trees.json");
    let limits = Limits {
        max_bytes: VECTORS.len(),
        ..Limits::TRANSCRIPT_LINE
    };
    let file = json::parse(VECTORS.as_bytes(), limits).unwrap();
    let cases = file.get("session_commits").unwrap().as_array().unwrap();
    assert!(!cases.is_empty());
    let text = |value: &Json, key: &str| value.get(key).unwrap().as_str().unwrap().to_string();
    for case in cases {
        let entries = case.get("entries").unwrap().as_array().unwrap();
        let content = |end: &str| -> Vec<String> {
            let of_kind = entries
                .iter()
                .filter(|one| text(one, "path").ends_with(end));
            of_kind.map(|one| text(one, "text")).collect()
        };
        let transcripts: Vec<Hashed> = content("/transcript")
            .iter()
            .map(|text| redacted(text))
            .collect();
        let manifests = content("/manifest").into_iter();
        let snapshots = manifests
            .zip(&transcripts)
            .map(|(manifest, transcript)| Snapshot {
                manifest: Manifest::parse(manifest.as_bytes()).unwrap(),
                transcript: Transcript::Hashed(transcript),
            });
        let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
        plan.replace_session(&key(&text(case, "session")), None, snapshots.collect())
            .unwrap();
        let commit = text(case, "commit");
        let (_, rest) = commit.split_once('\n').unwrap();
        let (people, message) = rest.split_once("\n\n").unwrap();
        let expected = format!("mark :1\n{people}\ndata {}\n{message}\nM ", message.len());
        assert!(stream(&plan, &[]).unwrap().contains(&expected));
    }
}

// REQ-REDACT-001, REQ-CAPTURE-005: a plan cannot hold a tree that a reader refuses.
#[test]
fn a_session_that_is_not_valid_is_not_planned() {
    let (one, other) = (redacted("one"), redacted("two"));
    let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
    let problem = |session: &str, snapshots: Vec<Snapshot<'_>>| {
        let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
        match plan.replace_session(&key(session), None, snapshots) {
            Err(PlanError::Session(error)) => error.problem,
            other => panic!("{other:?}"),
        }
    };
    let good = new_snapshot("codex:a", AT, &one);
    let wrong = Snapshot {
        transcript: Transcript::Hashed(&other),
        ..good.clone()
    };
    assert_eq!(problem("codex:a", vec![wrong]), SessionTreeProblem::Hash);
    let foreign = problem("codex:b", vec![good.clone()]);
    assert_eq!(foreign, SessionTreeProblem::OtherSession);
    let twice = problem("codex:a", vec![good.clone(), good.clone()]);
    assert_eq!(twice, SessionTreeProblem::Repeated);

    let session = key("codex:a");
    let empty = plan.replace_session(&session, None, vec![]);
    assert_eq!(empty, Err(PlanError::NoSnapshot));
    assert!(
        plan.is_empty(),
        "a refused change leaves the plan as it was"
    );
    plan.replace_session(&session, None, vec![good.clone()])
        .unwrap();
    let again = plan.replace_session(&session, None, vec![good]);
    assert_eq!(again, Err(PlanError::SessionTwice));
    let deleted = plan.delete_session(&session, id('1'));
    assert_eq!(deleted, Err(PlanError::SessionTwice));
    for (error, says) in [
        (PlanError::NoSnapshot, "deleted"),
        (PlanError::SessionTwice, "twice"),
        (PlanError::NoName, "bug"),
    ] {
        assert!(error.to_string().contains(says));
    }
}

// REQ-STORE-007: every ref moves from the value that the plan was computed from.
// The ledger cannot move until the session refs that deliver its snapshots have moved (D72).
#[test]
fn the_transaction_names_every_old_value_and_the_temporary_refs() {
    let transcript = redacted("x");
    let mut plan = StorePlan::records(Some(id('1')), at(AT), Word::Records, [link('a', AT)]);
    for (session, old) in [("codex:a", Some(id('3'))), ("codex:b", None)] {
        let snapshots = vec![new_snapshot(session, AT, &transcript)];
        plan.replace_session(&key(session), old, snapshots).unwrap();
    }
    plan.delete_session(&key("codex:c"), id('5')).unwrap();

    // Sessions are in the order of their IDs.
    let mut of_sessions: Vec<(String, &str)> = ["codex:a", "codex:b", "codex:c"]
        .map(|session| (key(session).id().as_str().to_string(), session))
        .to_vec();
    of_sessions.sort();
    let new_id = |session: &str| {
        if session == "codex:a" {
            id('7')
        } else {
            id('8')
        }
    };
    let mut ids = vec![id('6')];
    let written_ones = of_sessions
        .iter()
        .filter(|(_, session)| *session != "codex:c");
    ids.extend(written_ones.clone().map(|(_, session)| new_id(session)));
    let written = written(&plan, &[], &ids);
    assert_eq!(written.ledger_commit(), Some(&id('6')));

    let line = |digit: char| id(digit).as_str().to_string();
    let mut first = format!("start\nverify refs/register/ledger {}\n", line('1'));
    let mut expected = format!(
        "start\nupdate refs/register/ledger {} {}\n",
        line('6'),
        line('1')
    );
    for (_, session) in &of_sessions {
        let name = session_name(session);
        if *session == "codex:c" {
            expected += &format!("option no-deref\ndelete {name} {}\n", line('5'));
            continue;
        }
        first += &if *session == "codex:a" {
            format!("update {name} {} {}\n", line('7'), line('3'))
        } else {
            format!("create {name} {}\n", line('8'))
        };
        expected += &format!("verify {name} {}\n", new_id(session).as_str());
    }
    let mut deletions = format!(
        "option no-deref\ndelete refs/register/tmp/12-34-5/ledger {}\n",
        line('6')
    );
    for (session_id, session) in written_ones {
        let new = new_id(session);
        deletions += &format!(
            "option no-deref\ndelete refs/register/tmp/12-34-5/{session_id} {}\n",
            new.as_str()
        );
    }
    expected += &deletions;
    let current = refs(Some(id('1')), &[("codex:a", id('3')), ("codex:c", id('5'))]);
    let (start, input, moves) = pair(written.decide(&current));
    assert_eq!(start, first + "commit\n");
    assert_eq!(input, expected + "commit\n");
    assert_eq!(moves.ledger, Some(id('6')));
    let of = |session: &str| moves.sessions[key(session).id()].clone();
    assert_eq!(
        [of("codex:a"), of("codex:b"), of("codex:c")],
        [Some(id('7')), Some(id('8')), None]
    );
    assert_eq!(moves.sessions.len(), 3);

    let discard = String::from_utf8(written.discard().unwrap()).unwrap();
    assert_eq!(discard, format!("start\n{deletions}commit\n"));
}

// REQ-STORE-007
#[test]
fn a_plan_goes_on_only_from_the_store_that_it_was_computed_from() {
    let transcript = redacted("x");
    let snapshots = || vec![new_snapshot("codex:a", AT, &transcript)];
    let session = key("codex:a");
    let (base, old, new) = (id('1'), id('3'), id('7'));

    // Only a session: the ledger stays, and the transaction makes sure of that.
    let mut plan = StorePlan::records(Some(base.clone()), at(AT), Word::Records, []);
    plan.replace_session(&session, Some(old.clone()), snapshots())
        .unwrap();
    let one = written(&plan, &[], std::slice::from_ref(&new));
    let current =
        |ledger: &CommitId, at: &CommitId| refs(Some(ledger.clone()), &[("codex:a", at.clone())]);
    let (input, moves) = transaction(one.decide(&current(&base, &old)));
    let start = format!(
        "start\nverify refs/register/ledger {}\nupdate ",
        base.as_str()
    );
    assert!(input.starts_with(&start), "{input}");
    assert_eq!(moves.ledger, None);
    for (ledger, at, decision) in [
        (&base, &new, Decision::Nothing),
        (&id('2'), &new, Decision::Nothing),
        (&id('2'), &old, Decision::Moved),
        (&base, &id('4'), Decision::Moved),
    ] {
        assert_eq!(one.decide(&current(ledger, at)), decision);
    }
    assert_eq!(one.decide(&refs(Some(base.clone()), &[])), Decision::Moved);
    assert_eq!(
        one.decide(&refs(None, &[("codex:a", old.clone())])),
        Decision::Moved
    );

    // The same without a ledger, and with a session that must not exist yet.
    let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
    plan.replace_session(&session, None, snapshots()).unwrap();
    let first = written(&plan, &[], std::slice::from_ref(&new));
    let (input, _) = transaction(first.decide(&Refs::default()));
    assert!(input.starts_with("start\nverify refs/register/ledger\ncreate "));
    let taken = first.decide(&refs(None, &[("codex:a", old.clone())]));
    assert_eq!(taken, Decision::Moved);

    // A deletion.
    let mut plan = StorePlan::records(Some(base.clone()), at(AT), Word::Records, []);
    plan.delete_session(&session, old.clone()).unwrap();
    let gone = written(&plan, &[], &[]);
    assert_eq!(gone.discard(), None);
    assert_eq!(gone.decide(&refs(Some(id('2')), &[])), Decision::Nothing);
    assert_eq!(gone.decide(&current(&base, &new)), Decision::Moved);
    let (input, moves) = transaction(gone.decide(&current(&base, &old)));
    let line = format!("\noption no-deref\ndelete {} ", session_name("codex:a"));
    assert!(input.contains(&line));
    assert_eq!(moves.sessions[session.id()], None);
}

// REQ-STORE-007: a ref that is where the plan wants it does not move, and the rest goes through only while it stays there.
#[test]
fn a_session_that_is_done_already_is_checked_by_the_transaction() {
    let transcript = redacted("x");
    let (base, old, new) = (id('1'), id('3'), id('7'));
    let (stays, moves_on, gone) = (key("codex:a"), key("codex:b"), key("codex:c"));
    let mut plan = StorePlan::records(Some(base.clone()), at(AT), Word::Records, [link('a', AT)]);
    let snapshots = vec![new_snapshot("codex:a", AT, &transcript)];
    plan.replace_session(&stays, Some(old.clone()), snapshots)
        .unwrap();
    plan.delete_session(&gone, old.clone()).unwrap();
    let ids = [id('6'), new.clone()];
    let of = |ledger: &CommitId, session: &CommitId| {
        refs(Some(ledger.clone()), &[("codex:a", session.clone())])
    };
    let temporary = |plan: &StorePlan<'_>, ids: &[CommitId]| {
        let discard = written(plan, &[], ids).discard().unwrap();
        let discard = String::from_utf8(discard).unwrap();
        discard.strip_prefix("start\n").unwrap().to_string()
    };
    // In the order of the session IDs.
    let in_order = |mut lines: Vec<(&SessionKey, String)>| -> String {
        lines.sort_by_key(|(session, _)| session.id().clone());
        lines.into_iter().map(|(_, line)| line).collect()
    };
    let check_stays = format!("verify {} {}\n", session_name("codex:a"), new.as_str());
    let check_gone = format!("verify {}\n", session_name("codex:c"));

    // Only the ledger moves. The one session is there and the other is deleted.
    let both = written(&plan, &[], &ids);
    let (input, moves) = transaction(both.decide(&of(&base, &new)));
    let ledger = format!(
        "update refs/register/ledger {} {}\n",
        id('6').as_str(),
        base.as_str()
    );
    let checks = in_order(vec![(&stays, check_stays.clone()), (&gone, check_gone)]);
    let end = temporary(&plan, &ids);
    assert_eq!(input, format!("start\n{ledger}{checks}{end}"));
    assert_eq!((moves.ledger, moves.sessions.len()), (Some(id('6')), 0));
    assert_eq!(both.decide(&of(&id('2'), &new)), Decision::Moved);
    assert_eq!(both.decide(&of(&base, &id('4'))), Decision::Moved);

    // Only another session moves.
    let mut plan = StorePlan::records(Some(base.clone()), at(AT), Word::Records, []);
    for (session, of) in [("codex:a", &stays), ("codex:b", &moves_on)] {
        let snapshots = vec![new_snapshot(session, AT, &transcript)];
        plan.replace_session(of, Some(old.clone()), snapshots)
            .unwrap();
    }
    // Equal IDs do not matter here.
    let ids = [new.clone(), new.clone()];
    let one = written(&plan, &[], &ids);
    let current = refs(
        Some(base.clone()),
        &[("codex:a", new.clone()), ("codex:b", old.clone())],
    );
    let (input, moves) = transaction(one.decide(&current));
    let update = format!(
        "update {} {} {}\n",
        session_name("codex:b"),
        new.as_str(),
        old.as_str()
    );
    let lines = in_order(vec![(&stays, check_stays), (&moves_on, update)]);
    let ledger = format!("verify refs/register/ledger {}\n", base.as_str());
    let end = temporary(&plan, &ids);
    assert_eq!(input, format!("start\n{ledger}{lines}{end}"));
    assert_eq!(
        moves.sessions,
        [(moves_on.id().clone(), Some(new.clone()))].into()
    );

    // Nothing is left to do, so there is nothing to check either.
    let all = refs(
        Some(base),
        &[("codex:a", new.clone()), ("codex:b", new.clone())],
    );
    assert_eq!(one.decide(&all), Decision::Nothing);
}

// REQ-CAPTURE-005: FORMATS section 4. What is written can be read.
#[test]
fn a_session_with_more_snapshots_than_a_reader_takes_is_not_planned() {
    let texts: Vec<Hashed> = (0..=MAX_SNAPSHOTS)
        .map(|number| redacted(&number.to_string()))
        .collect();
    let snapshots: Vec<Snapshot<'_>> = texts
        .iter()
        .map(|text| new_snapshot("codex:a", AT, text))
        .collect();
    assert_eq!(snapshots.len(), 512);
    let session = key("codex:a");
    let plan_with = |snapshots: Vec<Snapshot<'_>>| {
        let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
        let planned = plan.replace_session(&session, None, snapshots);
        assert_eq!(plan.is_empty(), planned.is_err());
        planned
    };
    assert_eq!(plan_with(snapshots[1..].to_vec()), Ok(()));
    let refused = plan_with(snapshots.clone());
    assert_eq!(refused, Err(PlanError::TooManySnapshots));

    // The same when all but one are in the store.
    let kept = snapshots[1..].iter().map(|one| Snapshot {
        manifest: one.manifest.clone(),
        transcript: Transcript::Kept(BlobId::new(&"b".repeat(40)).unwrap()),
    });
    let kept: Vec<Snapshot<'_>> = kept.collect();
    let one_more = |count: usize| [&kept[..count], &snapshots[..1]].concat();
    assert_eq!(plan_with(one_more(510)), Ok(()));
    let refused = plan_with(one_more(511)).unwrap_err();
    assert_eq!(refused, PlanError::TooManySnapshots);
    let text = refused.to_string();
    assert!(text.contains("511") && text.contains("scrub"), "{text}");
    assert!(text.contains("--dry-run") && text.contains("all current snapshots"));
}

// REQ-NFR-008: what Git printed is taken only when it is one ID for each commit.
#[test]
fn the_answer_of_git_is_checked() {
    let plan = StorePlan::records(None, at(AT), Word::Records, [link('a', AT)]);
    let hex = "1".repeat(40);
    let good = [format!("{hex}\n"), "1".repeat(64) + "\n"];
    for printed in &good {
        let import = plan.import(run(), &BTreeSet::new());
        assert!(import.written(printed.as_bytes()).is_some());
    }
    let bad = [
        "".into(),
        "\n".into(),
        format!("{hex}\n{hex}\n"),
        "1".repeat(39),
        format!(" {hex}"),
    ];
    for printed in &bad {
        let import = plan.import(run(), &BTreeSet::new());
        assert!(import.written(printed.as_bytes()).is_none(), "{printed:?}");
    }
    let import = plan.import(run(), &BTreeSet::new());
    assert!(import.written(b"\xff").is_none());
}

// REQ-STORE-007: only a ref that this program made is taken for a leftover of it.
#[test]
fn a_temporary_ref_is_read_back_only_from_its_own_name() {
    let session = key("codex:a").id().as_str().to_string();
    for of in ["ledger", &session] {
        for run in [
            "0-0-0",
            "18446744073709551615-4294967295-4294967295",
            "12-34-5",
        ] {
            let name = format!("refs/register/tmp/{run}/{of}");
            let parsed = TempRef::parse(&name).unwrap();
            assert_eq!(parsed.name(), name);
            let of_session = parsed.session().map(|id| id.as_str());
            assert_eq!(of_session, (of != "ledger").then_some(of));
        }
    }
    let parsed = TempRef::parse("refs/register/tmp/12-34-5/ledger").unwrap();
    assert_eq!((parsed.run(), parsed.run().nanoseconds()), (run(), 12));
    for name in [
        "refs/register/ledger",
        "refs/register/tmp/12-34-5",
        "refs/register/tmp/12-34-5/",
        "refs/register/tmp/12-34-5/other",
        "refs/register/tmp/12-34-5/ledger/x",
        "refs/register/tmp/12-34/ledger",
        "refs/register/tmp/12-34-5-6/ledger",
        "refs/register/tmp/+12-34-5/ledger",
        "refs/register/tmp/012-34-5/ledger",
        "refs/register/tmp/12-34-4294967296/ledger",
        "refs/register/tmp/18446744073709551616-1-1/ledger",
        "refs/register/tmp/a-34-5/ledger",
        "x/refs/register/tmp/12-34-5/ledger",
    ] {
        assert_eq!(TempRef::parse(name), None, "{name}");
    }
    assert_eq!(delete_temporary(&[]), None);
    let input = delete_temporary(&[(parsed, id('1'))]).unwrap();
    let line = format!(
        "option no-deref\ndelete refs/register/tmp/12-34-5/ledger {}",
        id('1').as_str()
    );
    assert_eq!(
        String::from_utf8(input).unwrap(),
        format!("start\n{line}\ncommit\n")
    );
}

// REQ-NFR-008
#[test]
fn a_blob_id_is_hex_of_one_of_two_lengths() {
    for (text, is_id) in [
        ("a".repeat(40), true),
        ("0".repeat(64), true),
        ("a".repeat(41), false),
        ("A".repeat(40), false),
        (format!("{}\n", "a".repeat(39)), false),
        (String::new(), false),
    ] {
        let blob = BlobId::new(&text);
        assert_eq!(blob.is_some(), is_id, "{text:?}");
        assert!(blob.is_none_or(|blob| blob.as_str() == text));
    }
}

/// One commit of a stream as this test reads it: its ref, its parents and its files.
type Commit = (String, usize, Vec<(String, Vec<u8>)>);

/// Reads a stream by the grammar of `git fast-import`, as far as a plan may use it. None for anything else.
fn read_stream(mut rest: &[u8]) -> Option<Vec<Commit>> {
    fn line<'a>(rest: &mut &'a [u8]) -> Option<&'a str> {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let (line, after) = (&rest[..end], &rest[end + 1..]);
        *rest = after;
        std::str::from_utf8(line).ok()
    }
    fn data<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let size = line(rest)?.strip_prefix("data ")?.parse().ok()?;
        let (data, after) = rest.split_at_checked(size)?;
        *rest = after.strip_prefix(b"\n")?;
        Some(data)
    }
    let mut commits: Vec<Commit> = Vec::new();
    (line(&mut rest)? == "feature done").then_some(())?;
    loop {
        let next = line(&mut rest)?;
        if next == "done" {
            return rest.is_empty().then_some(commits);
        } else if let Some(name) = next.strip_prefix("commit ") {
            commits.push((name.to_string(), 0, vec![]));
            let marked = line(&mut rest)? == format!("mark :{}", commits.len());
            let written = line(&mut rest)?.starts_with("author ");
            let committed = line(&mut rest)?.starts_with("committer ");
            (marked && written && committed).then_some(())?;
            data(&mut rest)?;
        } else if next.starts_with("from ") || next.starts_with("merge ") {
            commits.last_mut()?.1 += 1;
        } else if let Some(path) = next.strip_prefix("M 100644 inline ") {
            let bytes = data(&mut rest)?.to_vec();
            commits.last_mut()?.2.push((path.to_string(), bytes));
        } else {
            (next == format!("get-mark :{}", commits.len())).then_some(())?;
        }
    }
}

/// Lines that mean something in a stream, and other bytes that could confuse a reader.
const PIECES: [&str; 10] = [
    "done\n",
    "D format\n",
    "\n",
    "data 5\n",
    "M 100644 inline x\n",
    "\0",
    "é",
    "\"",
    "reset refs/x\n",
    "a",
];

// REQ-REDACT-001, REQ-LEDGER-001: whatever a transcript says, the stream has exactly the files of the plan.
#[test]
fn no_content_can_change_what_a_stream_means() {
    #[derive(Debug)]
    struct Input {
        base: bool,
        links: Vec<u64>,
        transcripts: Vec<Vec<String>>,
    }
    let generate = |rng: &mut Rng, size: usize| Input {
        base: rng.below(2) == 0,
        links: (0..rng.below(4))
            .map(|_| AT + rng.below(3) as u64)
            .collect(),
        transcripts: (0..rng.below(3))
            .map(|_| {
                let texts = 0..1 + rng.below(2);
                let text = |_| {
                    (0..rng.below(size + 1))
                        .map(|_| *rng.pick(&PIECES))
                        .collect()
                };
                texts.map(text).collect()
            })
            .collect(),
    };
    check(3000, 12, generate, |input| {
        let texts: Vec<Vec<Hashed>> = input
            .transcripts
            .iter()
            .map(|texts| texts.iter().map(|text| redacted(text)).collect())
            .collect();
        let base = input.base.then(|| id('1'));
        let links = input.links.iter().map(|seconds| link('a', *seconds));
        let mut plan = StorePlan::records(base, at(AT), Word::Records, links.clone());
        let mut expected: Vec<Commit> = vec![];
        let mut sessions = vec![];
        for (number, texts) in texts.iter().enumerate() {
            let session = format!("codex:{number}");
            let of_each = texts.iter().zip(AT..);
            let snapshots: Vec<_> = of_each
                .map(|(text, ended)| new_snapshot(&session, ended, text))
                .collect();
            let mut files = vec![("format".to_string(), SESSION_FORMAT.to_vec())];
            for (one, text) in snapshots.iter().zip(texts) {
                let directory = format!("snapshots/{}", one.manifest.snapshot_id().as_str());
                files.push((
                    format!("{directory}/manifest"),
                    one.manifest.encode().to_vec(),
                ));
                files.push((format!("{directory}/transcript"), text.as_bytes().to_vec()));
            }
            plan.replace_session(&key(&session), None, snapshots)
                .unwrap();
            // What is written can be read.
            let leaves = files.iter().map(|(path, bytes)| Leaf {
                path,
                mode: MODE_FILE,
                content: Content::Bytes(bytes),
            });
            assert!(SessionTree::read(&key(&session), leaves).is_ok());
            let name = format!("refs/register/tmp/12-34-5/{}", key(&session).id().as_str());
            sessions.push((name, 0, files));
        }
        sessions.sort();
        let mut added: Vec<_> = links
            .map(|record| (record.path().to_string(), record.encode().to_vec()))
            .collect();
        added.sort();
        added.dedup();
        if !added.is_empty() {
            let format = [("format".to_string(), LEDGER_FORMAT.to_vec())];
            let format = format.into_iter().filter(|_| !input.base);
            let name = "refs/register/tmp/12-34-5/ledger".to_string();
            expected.push((name, usize::from(input.base), format.chain(added).collect()));
        }
        expected.extend(sessions);
        match plan.import(run(), &BTreeSet::new()).stream() {
            Some(stream) => read_stream(stream) == Some(expected),
            None => expected.is_empty() && plan.is_empty(),
        }
    });
}

// REQ-SYNC-006, REQ-STORE-007: the ledger of a remote gets a ref of its own, in the transaction that merges it.
#[test]
fn the_ledger_of_a_remote_is_kept_beside_the_merge() {
    let origin = RemoteName::new("origin").unwrap();
    let (theirs, path, _) = their_ledger();
    let with = |old: Option<char>, base: Option<char>| {
        let mut plan = StorePlan::merge(base.map(id), at(AT), id('2'), &theirs);
        plan.keep_remote_ledger(&origin, old.map(id), Some(id('2')))
            .unwrap();
        plan
    };
    const NAME: &str = "refs/register/remotes/origin/ledger";
    let current = |ledger: Option<char>, remote: Option<char>| Refs {
        remote: remote.map(id),
        ..refs(ledger.map(id), &[])
    };
    let of = |digit| id(digit).as_str().to_string();

    // The first one, into a store without a ledger.
    let plan = with(None, None);
    assert_eq!(plan.remote_ref(), Some(NAME));
    let (input, moves) = transaction(written(&plan, &[], &[]).decide(&current(None, None)));
    let expected = format!(
        "start\ncreate refs/register/ledger {two}\ncreate {NAME} {two}\ncommit\n",
        two = of('2')
    );
    assert_eq!(input, expected);
    assert_eq!((moves.ledger, moves.remote), (Some(id('2')), true));

    // A later one whose records are here already: only the ref of the remote moves.
    let plan = with(Some('3'), Some('1'));
    let all = [link('a', AT).path().to_string(), path];
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let one = written(&plan, &all, &[]);
    let (input, moves) = transaction(one.decide(&current(Some('1'), Some('3'))));
    let expected = format!(
        "start\nverify refs/register/ledger {}\nupdate {NAME} {} {}\ncommit\n",
        of('1'),
        of('2'),
        of('3')
    );
    assert_eq!(input, expected);
    assert_eq!((moves.ledger, moves.remote), (None, true));
    // What was done before is not done again, and nothing goes on from another commit than the planned one.
    let decide = |remote| one.decide(&current(Some('1'), remote));
    assert_eq!(decide(Some('2')), Decision::Nothing);
    assert_eq!(decide(Some('4')), Decision::Moved);
    assert_eq!(decide(None), Decision::Moved);
    assert_eq!(one.decide(&current(Some('5'), Some('3'))), Decision::Moved);

    // With the ref in place already, the rest is still done.
    let one = written(&plan, &all[..1], &[id('6')]);
    let (input, moves) = transaction(one.decide(&current(Some('1'), Some('2'))));
    assert!(!input.contains(NAME), "{input}");
    assert_eq!((moves.ledger, moves.remote), (Some(id('6')), false));
}

// REQ-LEDGER-005, REQ-SYNC-006: also a remote without a record is kept, and one can be forgotten.
#[test]
fn a_plan_can_be_about_nothing_but_the_ledger_of_a_remote() {
    let origin = RemoteName::new("origin").unwrap();
    let empty = Ledger::new();
    let mut plan = StorePlan::merge(None, at(AT), id('2'), &empty);
    assert!(plan.is_empty());
    assert_eq!(plan.remote_ref(), None);
    plan.keep_remote_ledger(&origin, None, Some(id('2')))
        .unwrap();
    assert!(!plan.is_empty());
    assert_eq!(stream(&plan, &[]), None);
    let (input, moves) = transaction(written(&plan, &[], &[]).decide(&Refs::default()));
    let expected = format!(
        "start\nverify refs/register/ledger\ncreate refs/register/remotes/origin/ledger {}\ncommit\n",
        id('2').as_str()
    );
    assert_eq!(input, expected);
    assert_eq!((moves.ledger, moves.remote), (None, true));

    let mut plan = StorePlan::records(None, at(AT), Word::Records, []);
    plan.keep_remote_ledger(&origin, Some(id('2')), None)
        .unwrap();
    let there = Refs {
        remote: Some(id('2')),
        ..Refs::default()
    };
    let (input, moves) = transaction(written(&plan, &[], &[]).decide(&there));
    let expected = format!(
        "start\nverify refs/register/ledger\noption no-deref\ndelete refs/register/remotes/origin/ledger {}\ncommit\n",
        id('2').as_str()
    );
    assert_eq!(input, expected);
    assert!(moves.remote);
    let gone = written(&plan, &[], &[]).decide(&Refs::default());
    assert_eq!(gone, Decision::Nothing);
}

/// The name of the ref that the store keeps for a session of a remote.
fn kept_name(remote: &str, session: &str) -> String {
    let id = key(session).id().as_str().to_string();
    format!("refs/register/remotes/{remote}/sessions/{}/{id}", &id[..2])
}

// REQ-SYNC-006, REQ-STORE-007: what the store keeps of the sessions of remotes moves in the transaction of the merge.
#[test]
fn the_sessions_of_remotes_are_kept_or_dropped_beside_the_ledger() {
    let [origin, other] = ["origin", "other"].map(|name| RemoteName::new(name).unwrap());
    let one = kept_name("origin", "codex:a");
    let two = kept_name("other", "codex:b");
    let mut plan = StorePlan::records(Some(id('1')), at(AT), Word::Records, []);
    assert!(plan.is_empty());
    let (a, b) = (key("codex:a"), key("codex:b"));
    plan.keep_remote_session(&origin, a.id(), None, Some(id('5')))
        .unwrap();
    plan.keep_remote_session(&other, b.id(), Some(id('6')), None)
        .unwrap();
    let twice = plan.keep_remote_session(&origin, a.id(), None, None);
    assert_eq!(twice, Err(PlanError::SessionTwice));
    assert!(!plan.is_empty());
    let names: Vec<&str> = plan.remote_session_refs().collect();
    assert_eq!(names, [one.as_str(), two.as_str()]);
    assert_eq!(stream(&plan, &[]), None);

    let now = |ledger, kept: &[(&str, char)]| Refs {
        remote_sessions: kept
            .iter()
            .map(|(name, commit)| (name.to_string(), id(*commit)))
            .collect(),
        ..refs(Some(id(ledger)), &[])
    };
    let written = written(&plan, &[], &[]);
    let of = |digit| id(digit).as_str().to_string();
    let (input, moves) = transaction(written.decide(&now('1', &[(&two, '6')])));
    let expected = format!(
        "start\nverify refs/register/ledger {}\ncreate {one} {}\noption no-deref\ndelete {two} {}\ncommit\n",
        of('1'),
        of('5'),
        of('6')
    );
    assert_eq!(input, expected);
    assert_eq!((moves.remote_sessions, moves.ledger), (2, None));
    // The half that was done is not done again.
    let (input, moves) = transaction(written.decide(&now('1', &[(&one, '5'), (&two, '6')])));
    assert!(!input.contains(&one), "{input}");
    assert_eq!(moves.remote_sessions, 1);
    let decide = |ledger, kept: &[(&str, char)]| written.decide(&now(ledger, kept));
    assert_eq!(decide('1', &[(&one, '5')]), Decision::Nothing);
    // Nothing goes on from another commit than the planned one.
    assert_eq!(decide('1', &[(&one, '7'), (&two, '6')]), Decision::Moved);
    assert_eq!(decide('1', &[(&two, '7')]), Decision::Moved);
    assert_eq!(decide('2', &[(&two, '6')]), Decision::Moved);
}

// REQ-SYNC-003, REQ-LEDGER-001, FORMATS section 3, "The commit": what is made for a remote stands on the ledger of the
// remote, has a word of its own, and moves no ref of the store.
#[test]
fn what_goes_to_a_remote_is_drafted_on_its_ledger() {
    let record = link('a', AT);
    let draft = Draft::ledger(Some(id('2')), at(AT + 1), [record.clone()]);
    assert_eq!(draft.parent(), Some(&id('2')));
    assert_eq!(draft.parents(), [id('2')]);
    let import = draft.import(run());
    let text = String::from_utf8(import.stream().unwrap().to_vec()).unwrap();
    let start = format!(
        "feature done\ncommit refs/register/tmp/12-34-5/ledger\nmark :1\nauthor {WHO} {seconds} +0000\ncommitter {WHO} {seconds} +0000\ndata 8\npublish\n\nfrom {two}\nM 100644 inline {path}\n",
        seconds = AT + 1,
        two = id('2').as_str(),
        path = record.path(),
    );
    assert!(text.starts_with(&start), "{text}");
    assert!(!text.contains("M 100644 inline format\n"));
    let written = import
        .written(format!("{}\n", id('9').as_str()).as_bytes())
        .unwrap();
    assert_eq!(written.ledger_commit(), Some(&id('9')));
    assert_eq!(written.session_commits().count(), 0);
    let discard = String::from_utf8(written.discard().unwrap()).unwrap();
    let temporary = "refs/register/tmp/12-34-5/ledger";
    let nine = id('9').as_str().to_string();
    let expected = format!("start\noption no-deref\ndelete {temporary} {nine}\ncommit\n");
    assert_eq!(discard, expected);

    // The first ledger of a remote has the format file, and no parent.
    let draft = Draft::ledger(None, at(AT), [record]);
    let import = draft.import(run());
    let text = String::from_utf8(import.stream().unwrap().to_vec()).unwrap();
    assert!(text.contains("M 100644 inline format\n") && !text.contains("\nfrom "));

    // Sessions have commits of the fixed form, which name no parent.
    let transcript = redacted("text\n");
    let mut draft = Draft::sessions(at(AT));
    for session in ["codex:a", "codex:b"] {
        let snapshot = new_snapshot(session, AT, &transcript);
        draft.add_session(&key(session), vec![snapshot]).unwrap();
    }
    assert_eq!(
        draft.add_session(&key("codex:c"), Vec::new()),
        Err(PlanError::NoSnapshot)
    );
    let import = draft.import(run());
    let printed = format!("{}\n{}\n", id('3').as_str(), id('4').as_str());
    let written = import.written(printed.as_bytes()).unwrap();
    assert_eq!(written.ledger_commit(), None);
    let commits: BTreeMap<_, _> = written.session_commits().collect();
    let mut ids = [key("codex:a"), key("codex:b")].map(|key| key.id().clone());
    ids.sort();
    let expected = [(&ids[0], &id('3')), (&ids[1], &id('4'))];
    assert_eq!(commits, BTreeMap::from(expected));

    assert_eq!(Draft::sessions(at(AT)).import(run()).stream(), None);
}

// REQ-SYNC-005, REQ-LEDGER-001, REQ-NFR-007: the remote's commit is the first parent and what was accepted last the second, and the
// commit is made also when the remote has every record already. A record of a newer format goes with the others. Every other draft
// without a record makes none.
#[test]
fn a_join_has_both_as_parents_also_without_a_new_record() {
    let record = link('1', AT);
    let commit = "5".repeat(40);
    let newer = format!("{{\"commit\":\"{commit}\",\"t\":\"link\",\"v\":2}}");
    let newer_path = format!("links/55/{commit}/{}", hex_digest(newer.as_bytes()));
    let ledger = |records: &[(&str, &[u8])]| {
        let files = [&[("format", LEDGER_FORMAT)], records].concat();
        let leaves = files.into_iter().map(|(path, bytes)| Leaf {
            path,
            mode: MODE_FILE,
            content: Content::Bytes(bytes),
        });
        Ledger::read(leaves).unwrap()
    };
    let (path, bytes) = (record.path(), record.encode());
    let (known, unknown) = ((path, bytes), (&newer_path[..], newer.as_bytes()));
    let last_ledger = ledger(&[known, unknown]);
    let sha256 = CommitId::new(&"b".repeat(64)).unwrap();
    let start = |first: &CommitId, second: &CommitId| {
        format!(
            "feature done\ncommit refs/register/tmp/12-34-5/ledger\nmark :1\nauthor {WHO} {AT} +0000\ncommitter {WHO} {AT} +0000\ndata 8\npublish\n\nfrom {}\nmerge {}\n",
            first.as_str(),
            second.as_str(),
        )
    };
    let file = |(path, bytes): (&str, &[u8])| {
        let head = format!("M 100644 inline {path}\ndata {}\n", bytes.len());
        [head.as_bytes(), bytes, b"\n"].concat()
    };
    for (theirs, last) in [(id('2'), id('3')), (sha256.clone(), sha256.clone())] {
        for (there, added) in [
            (ledger(&[known, unknown]), vec![]),
            (ledger(&[known]), vec![unknown]),
            (ledger(&[unknown]), vec![known]),
        ] {
            let last_id = last.clone();
            let last = (last.clone(), last_ledger.clone());
            let start = start(&theirs, &last_id);
            let join = Draft::join((theirs.clone(), &there), last, at(AT));
            assert_eq!(join.parent(), Some(&theirs));
            assert_eq!(join.parents(), [theirs.clone(), last_id.clone()]);
            let import = join.import(run());
            let files: Vec<u8> = added.iter().flat_map(|one| file(*one)).collect();
            let end = b"get-mark :1\ndone\n";
            let expected = [start.as_bytes(), &files, end].concat();
            assert_eq!(import.stream().unwrap(), expected);
            let written = format!("{}\n", id('9').as_str());
            let written = import.written(written.as_bytes()).unwrap();
            // The tree of the first parent and these paths are the union.
            let paths: Vec<&str> = added.iter().map(|(path, _)| *path).collect();
            assert_eq!(written.added(), paths);
        }
    }
    let nothing = Draft::ledger(Some(id('2')), at(AT), []);
    assert_eq!(nothing.import(run()).stream(), None);
}

const WHO: &str = "gitregister <gitregister@localhost>";

// REQ-STORE-007, REQ-LEDGER-001, REQ-INST-006. Git may move the refs of one
// transaction in any order. Try every subset of each transaction's public writes.
// model: Store.AnEntryHasItsSnapshot, Drain.AnEntryHasItsSnapshot
#[test]
fn a_plan_that_is_cut_anywhere_can_be_finished() {
    check(
        96,
        4,
        |rng, size| (0..size).map(|_| rng.below(2) == 0).collect::<Vec<_>>(),
        |again| {
            let text = redacted("one more turn\n");
            let mut before = Refs::default();
            let mut old = Ledger::new();
            let mut after = Ledger::new();
            let mut trees = BTreeMap::new();
            let mut news = BTreeMap::new();
            let mut entries = vec![];
            for (n, repeated) in again.iter().enumerate() {
                let name = format!("codex:{n}");
                let key = key(&name);
                let mut replaces = Vec::new();
                if *repeated {
                    let previous = manifest(&name, AT, "one");
                    let record = Record::new(Body::Session(previous.entry().clone())).unwrap();
                    old.insert(record.clone());
                    after.insert(record);
                    before.ledger = Some(id('a'));
                    let commit = id(char::from_digit(n as u32 + 1, 16).unwrap());
                    before.sessions.insert(key.id().clone(), commit.clone());
                    replaces.push(previous.snapshot_id().clone());
                    trees.insert(commit, previous);
                }
                let next = replacing(&name, AT + 1, "one more turn\n", replaces);
                let entry = Record::new(Body::Session(next.entry().clone())).unwrap();
                entries.push(entry.clone());
                after.insert(entry);
                news.insert(key.id().clone(), (key, next));
            }
            let mut plan =
                StorePlan::records(before.ledger.clone(), at(AT + 1), Word::Records, entries);
            let mut ids = vec![id('b')];
            let mut names = BTreeMap::new();
            for (n, (session, (key, next))) in news.iter().enumerate() {
                let commit = id(char::from_digit(n as u32 + 5, 16).unwrap());
                trees.insert(commit.clone(), next.clone());
                ids.push(commit);
                let snapshot = Snapshot {
                    manifest: next.clone(),
                    transcript: Transcript::Hashed(&text),
                };
                plan.replace_session(key, before.sessions.get(session).cloned(), vec![snapshot])
                    .unwrap();
                names.insert(session_name(key.as_str()), session.clone());
            }
            let write = written(&plan, &[], &ids);
            let (first, last, _) = pair(write.decide(&before));
            let check_cut = |cut: &Refs| {
                let ledger = if cut.ledger == before.ledger {
                    &old
                } else {
                    assert_eq!(cut.ledger, Some(id('b')));
                    &after
                };
                for (session, (key, _)) in &news {
                    if let Some(state) = ledger.session(key) {
                        let head = &trees[&cut.sessions[session]];
                        assert_eq!(head.body().session(), key);
                        for entry in state.current() {
                            assert!(
                                head.snapshot_id() == entry
                                    || head.body().replaces().contains(entry),
                                "{entry:?}, {head:?}"
                            );
                        }
                    }
                }
                if cut.ledger == before.ledger {
                    assert!(matches!(write.decide(cut), Decision::Transaction { .. }));
                }
            };
            let mut start = before.clone();
            for input in [&first, &last] {
                let writes: Vec<_> = input
                    .lines()
                    .filter_map(|line| {
                        let mut words = line.split_whitespace();
                        let action = words.next()?;
                        if !matches!(action, "update" | "create") {
                            return None;
                        }
                        Some((
                            words.next().unwrap(),
                            CommitId::new(words.next().unwrap()).unwrap(),
                        ))
                    })
                    .collect();
                for mask in 0..1 << writes.len() {
                    let mut cut = start.clone();
                    for (n, (name, next)) in writes.iter().enumerate() {
                        if mask & (1 << n) == 0 {
                            continue;
                        }
                        if *name == "refs/register/ledger" {
                            cut.ledger = Some(next.clone());
                        } else {
                            cut.sessions.insert(names[*name].clone(), next.clone());
                        }
                    }
                    check_cut(&cut);
                    if mask + 1 == 1 << writes.len() {
                        start = cut;
                    }
                }
            }
            start.ledger == Some(id('b')) && start.sessions.len() == again.len()
        },
    );
}

// REQ-STORE-007, D78. Receiving a tombstone is the opposite case.
// This merge also removes the copy of the remote's session.
#[test]
fn a_merge_publishes_the_tombstone_before_taking_any_copy_away() {
    use register_core::record::Tombstone;
    let session = key("codex:a");
    let stone = Tombstone::new(session.clone(), None, at(AT));
    let mut theirs = Ledger::new();
    theirs.insert(Record::new(Body::Tombstone(stone)).unwrap());
    let mut plan = StorePlan::merge(None, at(AT), id('9'), &theirs);
    plan.delete_session(&session, id('3')).unwrap();
    let remote = RemoteName::new("origin").unwrap();
    plan.keep_remote_session(&remote, session.id(), Some(id('4')), None)
        .unwrap();
    let name = plan.remote_session_refs().next().unwrap();
    let mut current = refs(None, &[("codex:a", id('3'))]);
    current.remote_sessions.insert(name.to_string(), id('4'));
    let (ledger, sessions, moves) = pair(written(&plan, &[], &[]).decide(&current));
    assert!(!ledger.contains("delete "));
    assert!(ledger.contains(&format!(
        "create refs/register/ledger {}\n",
        id('9').as_str()
    )));
    assert!(sessions.contains(&format!(
        "verify refs/register/ledger {}\n",
        id('9').as_str()
    )));
    for (name, old) in [
        (session_name("codex:a"), id('3')),
        (name.to_string(), id('4')),
    ] {
        assert!(ledger.contains(&format!("verify {name} {}\n", old.as_str())));
        assert!(sessions.contains(&format!(
            "option no-deref\ndelete {name} {}\n",
            old.as_str()
        )));
    }
    assert_eq!(moves.ledger, Some(id('9')));
    assert_eq!(moves.remote_sessions, 1);
    assert_eq!(moves.sessions[session.id()], None);
}
