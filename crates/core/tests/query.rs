//! What a query says of commits and sessions, given the records.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, LogicalLink, MODE_FILE};
use register_core::message;
use register_core::query::{
    CommitAnswer, Current, Filter, NamedSession, SessionFacts, SessionRow, Standing,
    commit_sessions, named_sessions, removed_at, session_facts, session_list, showing, sort_rows,
    started_sessions,
};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Manifest, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::names::LEDGER_FORMAT;
use register_kernel::sha256::hex_digest;

fn commit(number: u8) -> CommitId {
    CommitId::new(&hex_digest(&[number])[..40]).unwrap()
}

fn key(name: &str) -> SessionKey {
    SessionKey::new(name).unwrap()
}

fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn snapshot(number: u8) -> SnapshotId {
    SnapshotId::new(&hex_digest(&[b's', number])).unwrap()
}

fn link(of: u8, by: &str, kind: LinkKind, evidence: &[Evidence], time: u64) -> Record {
    let link = Link::new(
        commit(of),
        key(by),
        kind,
        evidence.to_vec(),
        None,
        vec![],
        at(time),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// A link by a hook, which saw the commit command.
fn agent(of: u8, by: &str, time: u64) -> Record {
    link(of, by, LinkKind::Agent, &[Evidence::ToolCommit], time)
}

fn void(of: u8, by: &str, time: u64) -> Record {
    Record::new(Body::Void(Void::new(commit(of), key(by), at(time)))).unwrap()
}

fn answer(of: u8, by: &str, voids: &[&Record], time: u64) -> Record {
    let after: Vec<RecordId> = voids.iter().map(|void| void.id().clone()).collect();
    let manual = LinkKind::Manual;
    let link = Link::new(commit(of), key(by), manual, vec![], None, after, at(time));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn tombstone(of: &str, which: Option<SnapshotId>, time: u64) -> Record {
    Record::new(Body::Tombstone(Tombstone::new(key(of), which, at(time)))).unwrap()
}

/// What a snapshot is about: its end, its bytes, and what it replaces.
fn body(of: &str, ended: u64, bytes: u64, replaces: &[SnapshotId]) -> SessionBody {
    body_by(of, None, ended, bytes, replaces)
}

/// The same for a session that `parent` started, if one did.
fn body_by(
    of: &str,
    parent: Option<&str>,
    ended: u64,
    bytes: u64,
    replaces: &[SnapshotId],
) -> SessionBody {
    let key = key(of);
    let counts = StatsParts {
        prompts: 1,
        responses: 2,
        tools: 3,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        parent: parent.map(self::key),
        provider: Provider::new(key.provider(), None, None, None, None).unwrap(),
        session: key,
        started: None,
        ended: at(ended),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "generic-jsonl", &hex_digest(b"")).unwrap(),
        replaces: replaces.to_vec(),
        scope: Scope::Repo,
    });
    body.unwrap()
}

fn entry(of: &str, number: u8, ended: u64, bytes: u64, replaces: &[u8]) -> SessionEntry {
    let replaces: Vec<SnapshotId> = replaces.iter().map(|number| snapshot(*number)).collect();
    SessionEntry::new(snapshot(number), body(of, ended, bytes, &replaces)).unwrap()
}

/// An entry of a snapshot that says who started the session.
fn entry_by(of: &str, parent: Option<&str>, number: u8, bytes: u64, replaces: &[u8]) -> Record {
    let replaces: Vec<SnapshotId> = replaces.iter().map(|number| snapshot(*number)).collect();
    let body = body_by(of, parent, 10, bytes, &replaces);
    recorded(&SessionEntry::new(snapshot(number), body).unwrap())
}

fn recorded(entry: &SessionEntry) -> Record {
    Record::new(Body::Session(entry.clone())).unwrap()
}

fn ledger(records: &[&Record]) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(Record::clone(record)));
    }
    ledger
}

/// The ledger with files of other records, each in the directory of a key in a class.
fn with_unknown(ledger: &Ledger, unknown: &[(&str, &str, &str)]) -> Ledger {
    let mut files: Vec<(String, Vec<u8>)> = ledger
        .files()
        .map(|(path, bytes)| (path.to_string(), bytes.to_vec()))
        .collect();
    for (class, key, text) in unknown {
        let id = hex_digest(text.as_bytes());
        let path = format!("{class}/{}/{key}/{id}", &key[..2]);
        files.push((path, text.as_bytes().to_vec()));
    }
    assert!(files.iter().any(|(_, bytes)| bytes == LEDGER_FORMAT));
    let leaves = files.iter().map(|(path, bytes)| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    });
    Ledger::read(leaves).unwrap()
}

/// A kind of link with the tags of its evidence.
type Shown = (LinkKind, Vec<String>);

/// The links of an answer, by session.
fn links(answer: &CommitAnswer) -> Vec<(&str, Vec<Shown>)> {
    let of = |link: &LogicalLink| {
        let tags = link.evidence().iter().map(Evidence::tag).collect();
        (link.kind(), tags)
    };
    let sessions = answer.sessions.iter();
    sessions
        .map(|one| (one.facts.key.as_str(), one.links.iter().map(of).collect()))
        .collect()
}

fn current(facts: &SessionFacts) -> &Current {
    match &facts.standing {
        Standing::Current(current) => current,
        other => panic!("{other:?}"),
    }
}

fn tags(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| tag.to_string()).collect()
}

const A: &str = "codex:a";
const B: &str = "my-agent:b";

// REQ-QUERY-001, REQ-LINK-001, REQ-LINK-003
#[test]
fn one_link_without_an_entry() {
    let one = agent(1, A, 5);
    let ledger = ledger(&[&one, &agent(2, B, 6)]);
    let answer = commit_sessions(&ledger, &commit(1), false);
    assert_eq!(answer.commit, commit(1));
    assert!(!answer.newer_format);
    let tool = (LinkKind::Agent, tags(&["tool-commit"]));
    assert_eq!(links(&answer), [(A, vec![tool])]);
    let session = &answer.sessions[0];
    assert_eq!(session.withdrawn, None);
    assert_eq!(session.links[0].at(), at(5));
    assert_eq!(
        session.facts,
        SessionFacts {
            key: key(A),
            standing: Standing::NeverCaptured,
            parent: None,
            newer_format: false,
        }
    );
    // A commit without records has an answer too.
    let nothing = commit_sessions(&ledger, &commit(3), true);
    assert_eq!((nothing.sessions.len(), nothing.newer_format), (0, false));
}

// REQ-LINK-004, REQ-LINK-006
#[test]
fn two_kinds_are_two_links_and_three_observations_are_one() {
    let (env, files) = (Evidence::Env("codex".to_string()), Evidence::Files(2));
    let kind = LinkKind::Agent;
    let records = [
        link(1, A, kind, &[Evidence::ToolCommit], 9),
        link(1, A, kind, &[env, Evidence::ToolCommit], 5),
        link(1, A, kind, &[files, Evidence::ToolCommit], 7),
        answer(1, A, &[], 3),
    ];
    let ledger = ledger(&records.each_ref());
    let answer = commit_sessions(&ledger, &commit(1), false);
    let agent = (kind, tags(&["env:codex", "files:2", "tool-commit"]));
    let manual = (LinkKind::Manual, vec![]);
    assert_eq!(links(&answer), [(A, vec![agent, manual])]);
    let link = &answer.sessions[0].links[0];
    assert_eq!((link.at(), link.records()), (at(5), 3));
}

// REQ-LINK-009
#[test]
fn a_withdrawn_pair_is_there_only_when_asked_for() {
    let first = void(1, A, 20);
    let mut ledger = ledger(&[&agent(1, A, 5), &agent(1, B, 6), &first]);
    let names = |ledger: &Ledger, all| -> Vec<(String, usize, Option<Time>)> {
        let sessions = commit_sessions(ledger, &commit(1), all)
            .sessions
            .into_iter();
        sessions
            .map(|one| {
                (
                    one.facts.key.as_str().to_string(),
                    one.links.len(),
                    one.withdrawn,
                )
            })
            .collect()
    };
    let shown = |name: &str, links, at| (name.to_string(), links, at);
    assert_eq!(names(&ledger, false), [shown(B, 1, None)]);
    let both = [shown(A, 0, Some(at(20))), shown(B, 1, None)];
    assert_eq!(names(&ledger, true), both);

    // A person links it again: only that link counts.
    ledger.insert(answer(1, A, &[&first], 30));
    let answer = commit_sessions(&ledger, &commit(1), false);
    assert_eq!(links(&answer)[0], (A, vec![(LinkKind::Manual, vec![])]));

    // And withdraws it again, in two clones. The time is that of the first that stands.
    ledger.insert(void(1, A, 50));
    ledger.insert(void(1, A, 40));
    assert_eq!(names(&ledger, false), [shown(B, 1, None)]);
    let both = [shown(A, 0, Some(at(40))), shown(B, 1, None)];
    assert_eq!(names(&ledger, true), both);
}

// REQ-LINK-009, REQ-QUERY-001, FORMATS section 3.2: every withdrawal of the pair, the oldest first, and whether a manual
// link answers it. Those of another session or another commit are not among them.
#[test]
fn each_withdrawal_of_a_pair_is_answered_or_not() {
    let [first, second, third] = [30, 20, 40].map(|time| void(1, A, time));
    let of = |ledger: &Ledger, all| -> Vec<(u64, bool)> {
        let answer = commit_sessions(ledger, &commit(1), all);
        let of_a = answer.sessions.iter().find(|one| one.facts.key == key(A));
        let withdrawals = of_a.map_or(&[][..], |one| &one.withdrawals);
        let each = withdrawals.iter();
        each.map(|one| (one.at.seconds(), one.answered)).collect()
    };
    let mut ledger = ledger(&[&agent(1, A, 5), &void(1, B, 25), &void(2, A, 26)]);
    assert_eq!(of(&ledger, true), []);
    ledger.insert(first.clone());
    ledger.insert(second.clone());
    assert_eq!(of(&ledger, true), [(20, false), (30, false)]);
    assert_eq!(of(&ledger, false), []);
    // A link of another pair answers nothing here.
    ledger.insert(answer(2, A, &[&first], 50));
    ledger.insert(answer(1, A, &[&second], 50));
    assert_eq!(of(&ledger, true), [(20, true), (30, false)]);
    let withdrawn = |ledger: &Ledger| {
        let answer = commit_sessions(ledger, &commit(1), true);
        answer.sessions[0].withdrawn
    };
    assert_eq!(withdrawn(&ledger), Some(at(30)));
    ledger.insert(answer(1, A, &[&first], 60));
    // Now a link counts, so the pair and its history are there without asking.
    for all in [false, true] {
        assert_eq!(of(&ledger, all), [(20, true), (30, true)]);
    }
    assert_eq!(withdrawn(&ledger), None);
    ledger.insert(third);
    assert_eq!(of(&ledger, true), [(20, true), (30, true), (40, false)]);
    assert_eq!(withdrawn(&ledger), Some(at(40)));
}

// REQ-LINK-009: a withdrawal of a pair that has no link.
#[test]
fn a_withdrawal_in_advance_is_shown_when_asked_for() {
    let ledger = ledger(&[&void(1, A, 20)]);
    assert!(
        commit_sessions(&ledger, &commit(1), false)
            .sessions
            .is_empty()
    );
    let all = commit_sessions(&ledger, &commit(1), true);
    assert_eq!(all.sessions[0].withdrawn, Some(at(20)));
}

// REQ-LINK-001
#[test]
fn sessions_and_commits_are_many_to_many() {
    let ledger = ledger(&[&agent(1, B, 1), &agent(1, A, 2), &agent(2, A, 3)]);
    let tool = || vec![(LinkKind::Agent, tags(&["tool-commit"]))];
    let first = commit_sessions(&ledger, &commit(1), false);
    assert_eq!(links(&first), [(A, tool()), (B, tool())]);
    let second = commit_sessions(&ledger, &commit(2), false);
    assert_eq!(links(&second), [(A, tool())]);
}

// REQ-QUERY-001, REQ-CAPTURE-005
#[test]
fn the_current_snapshot_that_a_reader_shows() {
    let (old, new, side) = (
        entry(A, 1, 10, 100, &[]),
        entry(A, 2, 20, 200, &[1]),
        entry(A, 3, 30, 150, &[]),
    );
    let one = ledger(&[&recorded(&old), &recorded(&new)]);
    let facts = session_facts(&one, &key(A));
    let shown = current(&facts);
    assert_eq!(shown.shown, snapshot(2));
    assert_eq!(shown.entry(), Some(&new));
    assert!(shown.others.is_empty() && !shown.diverged());

    let two = ledger(&[&recorded(&old), &recorded(&new), &recorded(&side)]);
    let facts = session_facts(&two, &key(A));
    let shown = current(&facts);
    assert_eq!(
        (&shown.shown, &shown.others),
        (&snapshot(2), &vec![snapshot(3)])
    );
    assert!(shown.diverged());
}

// REQ-CAPTURE-005: two entries of one snapshot, of which at least one is false (FORMATS section 3.3).
#[test]
fn entries_that_disagree_say_nothing_until_the_manifest_is_there() {
    let manifest = Manifest::new(body(A, 10, 100, &[]), Some("A title".to_string())).unwrap();
    let id = manifest.snapshot_id().clone();
    let lie = SessionEntry::new(id.clone(), body(A, 11, 100, &[])).unwrap();
    let both = ledger(&[&recorded(manifest.entry()), &recorded(&lie)]);
    let facts = session_facts(&both, &key(A));
    let shown = current(&facts);
    assert_eq!((&shown.shown, shown.entry()), (&id, None));
    assert!(shown.is_described_by(&manifest));

    let other = Manifest::new(body(A, 10, 100, &[]), None).unwrap();
    assert!(!shown.is_described_by(&other));
    let only_the_lie = ledger(&[&recorded(&lie)]);
    let facts = session_facts(&only_the_lie, &key(A));
    assert!(!current(&facts).is_described_by(&manifest));
}

// REQ-CAPTURE-005: each current snapshot can be the one to show, and no other can.
#[test]
fn another_current_snapshot_can_be_chosen() {
    let (old, new, side) = (
        entry(A, 1, 10, 100, &[]),
        entry(A, 2, 20, 200, &[1]),
        entry(A, 3, 30, 150, &[]),
    );
    let records = [&recorded(&old), &recorded(&new), &recorded(&side)];
    let two = ledger(&records);
    let chosen = showing(&two, &key(A), &snapshot(3)).unwrap();
    assert_eq!((&chosen.shown, chosen.entry()), (&snapshot(3), Some(&side)));
    assert_eq!(chosen.others, [snapshot(2)]);
    let facts = session_facts(&two, &key(A));
    let shown = showing(&two, &key(A), &snapshot(2));
    assert_eq!(shown.as_ref(), Some(current(&facts)));
    // One that was replaced, one that nobody made, and one of another session.
    assert_eq!(showing(&two, &key(A), &snapshot(1)), None);
    assert_eq!(showing(&two, &key(A), &snapshot(4)), None);
    assert_eq!(showing(&two, &key(B), &snapshot(2)), None);
    let removal = tombstone(A, None, 40);
    let purged = [&records[..], &[&removal]].concat();
    assert_eq!(showing(&ledger(&purged), &key(A), &snapshot(2)), None);
}

// REQ-LINK-003, REQ-PRIV-002
#[test]
fn a_purged_session_has_nothing_but_its_time() {
    let (first, second) = (tombstone(A, None, 40), tombstone(A, None, 50));
    let records = [&recorded(&entry(A, 1, 10, 100, &[])), &second, &first];
    let ledger = ledger(&records);
    let facts = session_facts(&ledger, &key(A));
    assert_eq!(facts.standing, Standing::Purged { at: at(40) });
    assert_eq!(removed_at(&ledger, &key(A), None), Some(at(40)));
    assert_eq!(removed_at(&ledger, &key(A), Some(&snapshot(1))), None);
    assert_eq!(removed_at(&ledger, &key(B), None), None);
}

// REQ-LINK-003, REQ-PRIV-002
#[test]
fn scrubbed_snapshots() {
    let (old, new) = (entry(A, 1, 10, 100, &[]), entry(A, 2, 20, 200, &[1]));
    let scrub = tombstone(A, Some(snapshot(2)), 40);
    let gone = ledger(&[&recorded(&old), &recorded(&new), &scrub]);
    let nothing = Standing::NoSnapshot {
        scrubbed: vec![snapshot(2)],
    };
    // The one that it replaced does not come back.
    assert_eq!(session_facts(&gone, &key(A)).standing, nothing);
    assert_eq!(removed_at(&gone, &key(A), Some(&snapshot(2))), Some(at(40)));
    assert_eq!(removed_at(&gone, &key(A), None), None);

    let side = entry(A, 3, 30, 150, &[]);
    let one_left = ledger(&[&recorded(&new), &recorded(&side), &scrub]);
    let facts = session_facts(&one_left, &key(A));
    let shown = current(&facts);
    assert_eq!(
        (&shown.shown, &shown.scrubbed),
        (&snapshot(3), &vec![snapshot(2)])
    );
    assert!(!shown.diverged());
}

// REQ-NFR-007
#[test]
fn records_of_a_newer_format_are_mentioned_where_they_belong() {
    let known = ledger(&[&agent(1, A, 1), &agent(2, B, 2)]);
    let (one, other) = (commit(1), commit(3));
    let (a, b) = (key(A), key(B));
    let link =
        |commit: &CommitId| format!(r#"{{"commit":"{}","t":"link","v":2}}"#, commit.as_str());
    let session = |class: &str, key: &SessionKey| {
        format!(r#"{{"session":"{}","t":"{class}","v":2}}"#, key.as_str())
    };
    let note = r#"{"t":"note","v":1}"#;
    let cases: [(&str, &str, String, [bool; 2]); 9] = [
        // The class, the key, the record; whether the commit and whether its session says so.
        ("links", one.as_str(), link(&one), [true, false]),
        (
            "voids",
            one.as_str(),
            link(&one).replace("link", "void"),
            [true, false],
        ),
        ("links", other.as_str(), link(&other), [false, false]),
        (
            "sessions",
            a.id().as_str(),
            session("session", &a),
            [false, true],
        ),
        (
            "tombstones",
            a.id().as_str(),
            session("tombstone", &a),
            [false, true],
        ),
        (
            "sessions",
            b.id().as_str(),
            session("session", &b),
            [false, false],
        ),
        // A class that this version does not know, before and after the others.
        ("a", one.as_str(), note.to_string(), [true, false]),
        ("zz", a.id().as_str(), note.to_string(), [false, true]),
        ("notes", other.as_str(), note.to_string(), [false, false]),
    ];
    for (class, key, record, [of_commit, of_session]) in cases {
        let ledger = with_unknown(&known, &[(class, key, &record)]);
        let answer = commit_sessions(&ledger, &one, false);
        let said = (answer.newer_format, answer.sessions[0].facts.newer_format);
        assert_eq!(said, (of_commit, of_session), "{class} {record}");
        assert_eq!(ledger.has_unknown_format_of_commit(&one), of_commit);
        assert_eq!(ledger.has_unknown_format_of_session(a.id()), of_session);
        assert_eq!(session_facts(&ledger, &a).newer_format, of_session);
    }
    assert!(!known.has_unknown_format_of_commit(&one));
    assert!(!Ledger::new().has_unknown_format_of_commit(&one));
}

// REQ-NFR-007: a session that only a newer version described is one of the list.
#[test]
fn a_session_with_records_of_a_newer_format_alone() {
    let a = key(A);
    let record = format!(r#"{{"session":"{A}","t":"session","v":2}}"#);
    let place = [("sessions", a.id().as_str(), &*record)];
    // With a link and without one.
    for known in [ledger(&[&agent(1, A, 1)]), Ledger::new()] {
        let ledger = with_unknown(&known, &place);
        let rows = session_list(&ledger, &Filter::default());
        assert_eq!(names(&rows), [(A, known.len())]);
        assert_eq!(rows[0].facts.standing, Standing::NeverCaptured);
        assert!(rows[0].facts.newer_format);
    }
}

fn names(rows: &[SessionRow]) -> Vec<(&str, usize)> {
    rows.iter()
        .map(|row| (row.facts.key.as_str(), row.commits))
        .collect()
}

// REQ-QUERY-005
#[test]
fn the_list_is_newest_first_and_counts_commits() {
    let records = [
        recorded(&entry("codex:old", 1, 10, 100, &[])),
        recorded(&entry("codex:new", 2, 30, 100, &[])),
        // The same end: by key.
        recorded(&entry("codex:y", 3, 20, 100, &[])),
        recorded(&entry("codex:x", 4, 20, 100, &[])),
        recorded(&entry("codex:purged", 5, 40, 100, &[])),
        tombstone("codex:purged", None, 50),
        agent(1, "codex:new", 1),
        // Two kinds are one commit.
        answer(1, "codex:new", &[], 1),
        agent(2, "codex:new", 1),
        agent(1, "codex:link-only", 1),
        agent(2, "codex:old", 1),
        void(2, "codex:old", 2),
        agent(3, "codex:taken-back", 1),
        void(3, "codex:taken-back", 2),
    ];
    let ledger = ledger(&records.iter().collect::<Vec<_>>());
    let rows = session_list(&ledger, &Filter::default());
    assert_eq!(
        names(&rows),
        [
            ("codex:new", 2),
            ("codex:x", 0),
            ("codex:y", 0),
            ("codex:old", 0),
            // Those without a time follow, by key.
            ("codex:link-only", 1),
            ("codex:purged", 0),
        ]
    );
    // Two parts of a list are one list after sorting.
    let (mut one, other): (Vec<_>, Vec<_>) = rows.iter().cloned().partition(|row| row.commits == 0);
    one.extend(other);
    sort_rows(&mut one);
    assert_eq!(one, rows);
}

// REQ-QUERY-005
#[test]
fn the_list_by_provider_and_by_commits() {
    let records = [
        recorded(&entry(A, 1, 10, 100, &[])),
        recorded(&entry(B, 2, 20, 100, &[])),
        agent(1, A, 1),
        agent(2, A, 1),
        agent(2, B, 1),
        agent(3, "codex:c", 1),
        void(3, "codex:c", 2),
    ];
    let ledger = ledger(&records.iter().collect::<Vec<_>>());
    let listed = |provider, commits: Option<&[u8]>| {
        let commits = commits.map(|all| all.iter().map(|n| commit(*n)).collect::<BTreeSet<_>>());
        let filter = Filter {
            provider,
            commits: commits.as_ref(),
        };
        let rows = session_list(&ledger, &filter);
        let owned = |(name, commits): (&str, usize)| (name.to_string(), commits);
        names(&rows).into_iter().map(owned).collect::<Vec<_>>()
    };
    let row = |name: &str, commits| (name.to_string(), commits);
    assert_eq!(listed(None, None), [row(B, 1), row(A, 2)]);
    assert_eq!(listed(Some("codex"), None), [row(A, 2)]);
    assert_eq!(listed(Some("code"), None), []);
    assert_eq!(listed(None, Some(&[1])), [row(A, 1)]);
    assert_eq!(listed(None, Some(&[1, 2, 3])), [row(B, 1), row(A, 2)]);
    assert_eq!(listed(Some("my-agent"), Some(&[1])), []);
    assert_eq!(listed(None, Some(&[3])), []);
    assert_eq!(listed(None, Some(&[])), []);
}

/// The sessions that a message with these lines names without a link, and whether each has an entry.
fn named(ledger: &Ledger, of: u8, keys: &[&str]) -> Vec<(String, bool)> {
    let lines = keys.iter().map(|key| format!("Agent-Session: {key}\n"));
    let said = message::read(lines.collect::<String>().as_bytes());
    let sessions = named_sessions(ledger, &commit(of), &said).into_iter();
    sessions
        .map(|NamedSession { key, has_entry }| (key.as_str().to_string(), has_entry))
        .collect()
}

// REQ-LINEAGE-002
#[test]
fn a_session_that_only_the_message_names_is_listed_apart_in_its_order() {
    let captured = recorded(&entry("codex:captured", 1, 10, 10, &[]));
    let ledger = ledger(&[
        &agent(1, "codex:linked", 5),
        // Another commit has a link to it, which says nothing of this one.
        &agent(2, "codex:elsewhere", 5),
        &captured,
        &tombstone("codex:purged", None, 6),
    ]);
    let keys = [
        "codex:z-unknown",
        "codex:linked",
        "codex:captured",
        "codex:elsewhere",
        "codex:purged",
    ];
    let expected = [
        ("codex:z-unknown".to_string(), false),
        ("codex:captured".to_string(), true),
        ("codex:elsewhere".to_string(), false),
        ("codex:purged".to_string(), false),
    ];
    assert_eq!(named(&ledger, 1, &keys), expected);
    assert_eq!(named(&ledger, 1, &[]), []);
    // It is no session of the commit.
    let answer = commit_sessions(&ledger, &commit(1), true);
    assert_eq!(answer.sessions.len(), 1);
}

// REQ-LINEAGE-002, REQ-LINK-009
#[test]
fn a_pair_that_a_person_decided_is_not_listed_as_named() {
    let withdrawn = void(1, "codex:withdrawn", 5);
    let answered = void(1, "codex:answered", 5);
    let ledger = ledger(&[
        &agent(1, "codex:withdrawn", 4),
        &withdrawn,
        &void(1, "codex:never-linked", 5),
        &answered,
        &answer(1, "codex:answered", &[&answered], 6),
    ]);
    let keys = ["codex:withdrawn", "codex:never-linked", "codex:answered"];
    assert_eq!(named(&ledger, 1, &keys), []);
    // A withdrawal is about one commit.
    assert_eq!(named(&ledger, 2, &keys).len(), 3);
}

// REQ-LINEAGE-002, REQ-NFR-007: an entry that this version cannot read is no entry here (FORMATS section 3.3).
#[test]
fn an_entry_of_a_newer_format_is_not_counted_as_one() {
    let session = key("codex:newer");
    let text = r#"{"session":"codex:newer","t":"session","v":2}"#;
    let ledger = with_unknown(&ledger(&[]), &[("sessions", session.id().as_str(), text)]);
    let expected = [("codex:newer".to_string(), false)];
    assert_eq!(named(&ledger, 1, &["codex:newer"]), expected);
    assert!(session_facts(&ledger, &session).newer_format);
}

/// Of each session of the list, by key: who started it, and how many it started.
fn family(ledger: &Ledger) -> Vec<(String, Option<String>, u64)> {
    let rows = session_list(ledger, &Filter::default()).into_iter();
    let mut rows: Vec<_> = rows
        .map(|row| {
            let parent = row.facts.parent.map(|key| key.as_str().to_string());
            (row.facts.key.as_str().to_string(), parent, row.started)
        })
        .collect();
    rows.sort();
    rows
}

fn member(key: &str, parent: Option<&str>, started: u64) -> (String, Option<String>, u64) {
    (key.to_string(), parent.map(str::to_string), started)
}

// REQ-CAPTURE-010, REQ-QUERY-005, FORMATS section 8: a session with two sub-sessions, one of which started a third. The list
// and the facts of each say the same.
#[test]
fn a_session_and_those_that_it_started() {
    let records = [
        entry_by("codex:main", None, 1, 100, &[]),
        entry_by("codex:one", Some("codex:main"), 2, 100, &[]),
        entry_by("codex:two", Some("codex:main"), 3, 100, &[]),
        entry_by("codex:three", Some("codex:one"), 4, 100, &[]),
        // One of whose parent there is only a link, and one of whose parent there is nothing.
        entry_by("codex:x", Some("codex:linked"), 5, 100, &[]),
        entry_by("codex:y", Some("codex:nowhere"), 6, 100, &[]),
        agent(1, "codex:linked", 1),
        // The same name of another agent is another session.
        entry_by("other:main", None, 7, 100, &[]),
    ];
    let ledger = ledger(&records.each_ref());
    let expected = [
        member("codex:linked", None, 1),
        member("codex:main", None, 2),
        member("codex:one", Some("codex:main"), 1),
        member("codex:three", Some("codex:one"), 0),
        member("codex:two", Some("codex:main"), 0),
        member("codex:x", Some("codex:linked"), 0),
        member("codex:y", Some("codex:nowhere"), 0),
        member("other:main", None, 0),
    ];
    assert_eq!(family(&ledger), expected);
    let started = started_sessions(&ledger);
    for (name, parent, count) in &expected {
        let facts = session_facts(&ledger, &key(name));
        assert_eq!(facts.parent, parent.as_deref().map(key), "{name}");
        assert_eq!(started.get(&key(name)).copied().unwrap_or(0), *count);
    }
    assert_eq!(started.get(&key("codex:nowhere")), Some(&1));
}

// REQ-CAPTURE-010, FORMATS section 8: "the entries of the current snapshot count, and of different entries of that snapshot the
// one with the smaller record ID". A session is counted once, for that parent.
#[test]
fn entries_that_disagree_about_the_parent() {
    let (p, q) = (Some("codex:p"), Some("codex:q"));
    let first = entry_by(A, p, 1, 100, &[]);
    let shown = |records: &[&Record]| {
        let ledger = ledger(records);
        let count = |name| {
            let started = started_sessions(&ledger);
            started.get(&key(name)).copied().unwrap_or(0)
        };
        let parent = session_facts(&ledger, &key(A)).parent;
        let parent = parent.map(|key| key.as_str().to_string());
        (parent, count("codex:p"), count("codex:q"))
    };
    let by = |name: Option<&str>, p, q| (name.map(str::to_string), p, q);
    assert_eq!(shown(&[&first]), by(p, 1, 0));
    // A later capture says another one, or none.
    assert_eq!(shown(&[&first, &entry_by(A, q, 2, 50, &[1])]), by(q, 0, 1));
    assert_eq!(
        shown(&[&first, &entry_by(A, None, 2, 50, &[1])]),
        by(None, 0, 0)
    );
    // The session diverged: the one with more bytes is shown.
    assert_eq!(shown(&[&first, &entry_by(A, q, 2, 99, &[])]), by(p, 1, 0));
    assert_eq!(shown(&[&first, &entry_by(A, q, 2, 101, &[])]), by(q, 0, 1));
    // Two entries of the snapshot that is shown, one of them false. The bytes change the record IDs, so that each is the
    // smaller one for some. One that names nobody is an answer like any other.
    let mut seen = BTreeSet::new();
    for (name, answer) in [(q, by(q, 0, 1)), (None, by(None, 0, 0))] {
        for bytes in 100..116 {
            let other = entry_by(A, name, 1, bytes, &[]);
            let is_first = first.id() < other.id();
            let expected = if is_first {
                by(p, 1, 0)
            } else {
                answer.clone()
            };
            assert_eq!(shown(&[&first, &other]), expected);
            assert_eq!(shown(&[&other, &first]), expected);
            seen.insert((name, is_first));
        }
    }
    assert_eq!(seen.len(), 4, "both orders of the record IDs occur");
    // They can agree about the parent and disagree about something else.
    assert_eq!(shown(&[&first, &entry_by(A, p, 1, 101, &[])]), by(p, 1, 0));
}

// REQ-CAPTURE-010, FORMATS sections 3.3 and 8: a session of which no snapshot is left has entries all the same, and "is settled
// as section 3.3 settles it for the family": the smallest snapshot ID, then the smallest record ID. So its parent is the one
// that the family has, and it is counted once, for that one.
#[test]
fn a_session_without_a_snapshot_still_has_a_parent() {
    let names = [None, Some("codex:p"), Some("codex:q")];
    let parents = ["codex:p", "codex:q"].map(|name| entry_by(name, None, 9, 100, &[]));
    let numbers = if snapshot(1) < snapshot(2) {
        [1, 2]
    } else {
        [2, 1]
    };
    let [small, large] = numbers;
    let mut seen = BTreeSet::new();
    // Each way in which two entries of one snapshot and one of a later snapshot can name a parent or none.
    for number in 0..27 {
        let [one, two, three] = [number % 3, number / 3 % 3, number / 9].map(|place| names[place]);
        for (early, late) in [(small, large), (large, small)] {
            let first = entry_by(A, one, early, 100, &[]);
            let second = entry_by(A, two, early, 101, &[]);
            let later = entry_by(A, three, late, 100, &[early]);
            let is_first = first.id() < second.id();
            let expected = match (early == small, is_first) {
                (false, _) => three,
                (true, true) => one,
                (true, false) => two,
            };
            let expected = expected.map(key);
            for (removal, is_purge) in [
                (tombstone(A, None, 40), true),
                (tombstone(A, Some(snapshot(late)), 40), false),
            ] {
                let records = [&first, &second, &later, &parents[0], &parents[1], &removal];
                let ledger = ledger(&records);
                let facts = session_facts(&ledger, &key(A));
                let is_purged = matches!(facts.standing, Standing::Purged { .. });
                assert_eq!((&facts.parent, is_purged), (&expected, is_purge));
                assert_eq!(
                    ledger.ancestors(&key(A)).first().copied(),
                    expected.as_ref()
                );
                let counted = expected.iter().map(|parent| (parent.clone(), 1));
                let started = started_sessions(&ledger);
                assert_eq!(Vec::from_iter(started), Vec::from_iter(counted));
            }
            seen.insert(is_first);
        }
    }
    assert_eq!(seen.len(), 2, "both orders of the record IDs occur");
}
