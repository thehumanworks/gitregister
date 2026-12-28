//! The verdicts of `check` (ARCHITECTURE section 5.7, FORMATS section 8, DECISIONS D54 point 2).

use Outcome::{Holds, NotChecked, Violated};
use std::slice::from_ref;

use register_core::check::{
    Gap, History, Item, Mark, Outcome, Policy, Range, RangeCommit, RemoteLedger, Signature,
    SnapshotState, Transcript, Verdict, Violation, linked, linked_sessions, outcome, signed,
    transcripts,
};
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::ledger::Ledger;
use register_core::message;
use register_core::query::session_facts;
use register_core::record::{
    Body, Evidence, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::sha256::hex_digest;

const K: &str = "codex:k";
const OTHER: &str = "codex:other";
const PERSON: &str = "ana@example.com";
const AGENT: &str = "noreply@anthropic.com";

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

fn link(of: u8, by: &str, kind: LinkKind, evidence: &[Evidence]) -> Record {
    let link = Link::new(
        commit(of),
        key(by),
        kind,
        evidence.to_vec(),
        None,
        vec![],
        at(5),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn agent(of: u8, by: &str) -> Record {
    link(of, by, LinkKind::Agent, &[Evidence::ToolCommit])
}

fn void(of: u8, by: &str) -> Record {
    Record::new(Body::Void(Void::new(commit(of), key(by), at(6)))).unwrap()
}

fn tombstone(of: &str, which: Option<u8>) -> Record {
    let tombstone = Tombstone::new(key(of), which.map(snapshot), at(9));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

fn entry(of: &str, number: u8) -> Record {
    entry_after(of, number, &[])
}

/// An entry of a snapshot that replaces others.
fn entry_after(of: &str, number: u8, replaces: &[u8]) -> Record {
    let key = key(of);
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        parent: None,
        provider: Provider::new(key.provider(), None, None, None, None).unwrap(),
        session: key,
        started: None,
        ended: at(8),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(1, "generic-jsonl", &hex_digest(b"")).unwrap(),
        replaces: replaces.iter().map(|one| snapshot(*one)).collect(),
        scope: Scope::Repo,
    });
    let entry = SessionEntry::new(snapshot(number), body.unwrap()).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

fn ledger(records: &[Record]) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(record.clone()));
    }
    ledger
}

/// A commit by a person, with what the ledger says of it and `text` as its message.
fn in_range(ledger: &Ledger, number: u8, text: &str) -> RangeCommit {
    let id = commit(number);
    RangeCommit {
        said: message::read(text.as_bytes()),
        author: PERSON.to_string(),
        committer: PERSON.to_string(),
        pairs: ledger.pairs_of_commit(&id),
        newer_format: false,
        links_not_read: false,
        id,
    }
}

fn range(commits: Vec<RangeCommit>) -> Range {
    Range {
        commits,
        is_cut: false,
        queue_not_read: false,
    }
}

fn names(key: &str) -> String {
    format!("subject\n\nAgent-Session: {key}\n")
}

/// The policy `linked` for one commit.
fn linked_one(records: &[Record], text: &str) -> Verdict {
    linked(&range(vec![in_range(&ledger(records), 1, text)]), &[])
}

/// A thing that was not read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Missing {
    Nothing,
    NewerFormat,
    Links,
    MoreNamed,
    Cut,
    Queue,
}

const EVERY: [Missing; 6] = [
    Missing::Nothing,
    Missing::NewerFormat,
    Missing::Links,
    Missing::MoreNamed,
    Missing::Cut,
    Missing::Queue,
];

fn without(mut range: Range, missing: Missing) -> Range {
    let first = &mut range.commits[0];
    match missing {
        Missing::Nothing => {}
        Missing::NewerFormat => first.newer_format = true,
        Missing::Links => first.links_not_read = true,
        Missing::MoreNamed => first.said.names_more = true,
        Missing::Cut => range.is_cut = true,
        Missing::Queue => range.queue_not_read = true,
    }
    range
}

/// An item about nothing in particular.
fn item<R>(reason: R) -> Item<R> {
    Item {
        commit: None,
        session: None,
        snapshot: None,
        remote: None,
        ledger_commit: None,
        mark: None,
        reason,
    }
}

fn violation(reason: Violation) -> Item<Violation> {
    item(reason)
}

fn gap(reason: Gap) -> Item<Gap> {
    item(reason)
}

// REQ-FORGE-003, REQ-LINEAGE-003: every combination of what the commit has and what was not read, for each kind of mark.
#[test]
fn linked_by_what_is_there_and_what_was_not_read() {
    let (there, gone) = (agent(1, K), void(1, K));
    #[rustfmt::skip]
    let table = [
        ("there", vec![there.clone()],
            [Holds, NotChecked, NotChecked, NotChecked, NotChecked, Holds]),
        // A person withdrew it. That a queue was not read counts all the same: the commit lacks the link.
        ("withdrawn", vec![there, gone],
            [Violated, NotChecked, NotChecked, Violated, Violated, NotChecked]),
        ("missing", vec![],
            [Violated, NotChecked, NotChecked, Violated, Violated, NotChecked]),
    ];
    for (name, records, expected) in table {
        let ledger = ledger(&records);
        for (missing, expected) in EVERY.into_iter().zip(expected) {
            let mut by_agent = in_range(&ledger, 1, "subject");
            by_agent.author = AGENT.to_string();
            for commit in [in_range(&ledger, 1, &names(K)), by_agent] {
                let verdict = linked(&without(range(vec![commit]), missing), &[]);
                assert_eq!(
                    verdict.result(),
                    expected,
                    "{name}, {missing:?}: {verdict:?}"
                );
                assert_eq!((verdict.policy, verdict.checked), (Policy::Linked, 1));
            }
        }
    }
}

// REQ-FORGE-003
#[test]
fn linked_names_the_commit_and_the_mark() {
    let id = Some(commit(1));
    let named = |session: &str, reason| Item {
        commit: id.clone(),
        session: Some(key(session)),
        mark: Some(Mark::Named),
        ..violation(reason)
    };
    let to_named = Violation::NoLinkToTheNamedSession;
    let two = format!("{}Agent-Session: {OTHER}\n", names(K));
    // Linked to another session only, to one of two, to none.
    let verdict = linked_one(&[agent(1, OTHER)], &names(K));
    assert_eq!(verdict.failures, [named(K, to_named)]);
    let verdict = linked_one(&[agent(1, OTHER)], &two);
    assert_eq!(verdict.failures, [named(K, to_named)]);
    let verdict = linked_one(&[agent(2, K)], &two);
    let both = [named(K, to_named), named(OTHER, to_named)];
    assert_eq!((verdict.failures, verdict.checked), (both.to_vec(), 1));

    // An address wants any link, and is one mark wherever it stands.
    let co_author = format!("s\n\nCo-authored-by: Claude <{AGENT}>\n");
    let by_address = Item {
        commit: id.clone(),
        mark: Some(Mark::Address),
        ..violation(Violation::NoLink)
    };
    let verdict = linked_one(&[], &co_author);
    assert_eq!(verdict.failures, from_ref(&by_address));
    assert_eq!(linked_one(&[agent(1, OTHER)], &co_author).result(), Holds);
    let verdict = linked_one(&[], &format!("{co_author}Agent-Session: {K}\n"));
    assert_eq!(verdict.failures, [named(K, to_named), by_address]);
}

// REQ-FORGE-003
#[test]
fn a_commit_is_marked_by_an_address_in_each_place() {
    let more = ["bot@example.com".to_string()];
    let result = |author: &str, committer: &str, text: &str| {
        let mut commit = in_range(&Ledger::new(), 1, text);
        commit.author = author.to_string();
        commit.committer = committer.to_string();
        let verdict = linked(&range(vec![commit]), &more);
        (verdict.checked, verdict.failures.len())
    };
    assert_eq!(result(PERSON, PERSON, "s"), (0, 0));
    assert_eq!(result(PERSON, PERSON, "s\nCo-authored-by: A <a@b>"), (0, 0));
    assert_eq!(result("NoReply@Anthropic.com", PERSON, "s"), (1, 1));
    assert_eq!(result(PERSON, AGENT, "s"), (1, 1));
    assert_eq!(result(AGENT, AGENT, "s"), (1, 1));
    assert_eq!(result(PERSON, "Bot@example.com", "s"), (1, 1));
    let co_author = "s\nco-authored-by: B <BOT@example.com>";
    assert_eq!(result(PERSON, PERSON, co_author), (1, 1));
}

// REQ-FORGE-003, REQ-LINEAGE-003, REQ-LINEAGE-005: a recorded link counts whatever its kind. A candidate (the link of
// another commit) and a line of the message do not.
#[test]
fn what_satisfies_linked_is_a_recorded_link() {
    let derived = link(1, K, LinkKind::Derived, &[Evidence::Trailer]);
    let manual = link(1, K, LinkKind::Manual, &[]);
    let assisted = link(1, K, LinkKind::Assisted, &[Evidence::Files(1)]);
    for record in [derived, manual, assisted] {
        assert_eq!(linked_one(&[record], &names(K)).result(), Holds);
    }
    assert_eq!(linked_one(&[agent(2, K)], &names(K)).result(), Violated);
    assert_eq!(linked_one(&[entry(K, 1)], &names(K)).result(), Violated);
    // A link that somebody withdrew from another commit.
    let records = [agent(1, K), void(2, K)];
    assert_eq!(linked_one(&records, &names(K)).result(), Holds);
}

// REQ-FORGE-003: what was not read is said of the commit that it touches, and only when that one is marked.
#[test]
fn linked_says_what_it_did_not_check() {
    let of_commit = |reason| Item {
        commit: Some(commit(1)),
        ..gap(reason)
    };
    let all = |text: &str| {
        let mut commit = in_range(&Ledger::new(), 1, text);
        (commit.newer_format, commit.links_not_read) = (true, true);
        commit.said.names_more = !commit.said.sessions.is_empty();
        let mut range = range(vec![commit]);
        (range.is_cut, range.queue_not_read) = (true, true);
        linked(&range, &[])
    };
    let queue = Item {
        session: Some(key(K)),
        mark: Some(Mark::Named),
        ..of_commit(Gap::QueueNotRead)
    };
    let verdict = all(&names(K));
    assert_eq!(verdict.failures, []);
    let expected = [
        gap(Gap::RangeIsCut),
        of_commit(Gap::NewerFormat),
        of_commit(Gap::LinksNotRead),
        of_commit(Gap::TooManyNamedSessions),
        queue,
    ];
    assert_eq!(verdict.not_checked, expected);

    let verdict = all("no mark");
    assert_eq!(verdict.not_checked, [gap(Gap::RangeIsCut)]);
    assert_eq!((verdict.checked, verdict.result()), (0, NotChecked));

    // One commit does not hide the other.
    let unread = |number| {
        let mut commit = in_range(&Ledger::new(), number, &names(K));
        commit.newer_format = number == 1;
        commit
    };
    let verdict = linked(&range(vec![unread(1), unread(2)]), &[]);
    assert_eq!(verdict.not_checked, [of_commit(Gap::NewerFormat)]);
    assert_eq!(verdict.failures.len(), 1);
    assert_eq!(verdict.failures[0].commit, Some(commit(2)));
    assert_eq!((verdict.checked, verdict.result()), (2, Violated));
}

/// The state of a session as the ledger and the store give it.
fn transcript(ledger: &Ledger, session: &str, snapshots: &[(u8, SnapshotState)]) -> Transcript {
    Transcript {
        facts: session_facts(ledger, &key(session)),
        snapshots: snapshots
            .iter()
            .map(|(number, state)| (snapshot(*number), *state))
            .collect(),
    }
}

// REQ-FORGE-003: every combination of what a session has and what was not read. A violation is certain when neither the
// session's part in the range nor what is wrong with it can be changed by what was not read.
#[test]
fn transcripts_by_what_is_there_and_what_was_not_read() {
    use SnapshotState as S;
    let captured = || vec![agent(1, K), entry(K, 1)];
    let with = |more: Record| [captured(), vec![more]].concat();
    let good = [Holds, NotChecked, NotChecked, Holds, NotChecked, NotChecked];
    let stated = [
        Violated, NotChecked, NotChecked, Violated, Violated, Violated,
    ];
    let absent = [
        Violated, NotChecked, NotChecked, Violated, Violated, NotChecked,
    ];
    let open = [NotChecked; 6];
    // The last column is a record of a newer format about the session.
    #[rustfmt::skip]
    let table = [
        ("here", captured(), Some(S::Here), good, NotChecked),
        ("purged", with(tombstone(K, None)), None, stated, Violated),
        ("scrubbed", with(tombstone(K, Some(1))), None, stated, NotChecked),
        ("damaged", captured(), Some(S::Damaged), stated, NotChecked),
        ("on no remote", captured(), Some(S::NoRemoteHasIt), stated, NotChecked),
        ("never captured", vec![agent(1, K)], None, absent, NotChecked),
        ("not here", captured(), Some(S::NotHere), open, NotChecked),
        ("not reached", captured(), Some(S::RemoteNotReached), open, NotChecked),
        ("newer", captured(), Some(S::NewerFormat), open, NotChecked),
        // Nobody looked.
        ("no state", captured(), None, open, NotChecked),
    ];
    for (name, records, state, expected, with_newer) in table {
        let ledger = ledger(&records);
        let states: Vec<_> = state.into_iter().map(|state| (1, state)).collect();
        let mut one = transcript(&ledger, K, &states);
        let commits = || range(vec![in_range(&ledger, 1, "subject")]);
        for (missing, expected) in EVERY.into_iter().zip(expected) {
            let verdict = transcripts(&without(commits(), missing), from_ref(&one));
            assert_eq!(
                verdict.result(),
                expected,
                "{name}, {missing:?}: {verdict:?}"
            );
            assert_eq!((verdict.policy, verdict.checked), (Policy::Transcripts, 1));
        }
        one.facts.newer_format = true;
        let verdict = transcripts(&commits(), &[one]);
        assert_eq!(
            verdict.result(),
            with_newer,
            "{name}, newer session: {verdict:?}"
        );
    }
}

// REQ-FORGE-003
#[test]
fn transcripts_gives_the_reason_for_each_state() {
    use SnapshotState as S;
    let about = |number: Option<u8>| (Some(key(K)), number.map(snapshot));
    let judge = |records: &[Record], states: &[(u8, S)]| {
        let ledger = ledger(records);
        let commits = range(vec![in_range(&ledger, 1, "subject")]);
        let verdict = transcripts(&commits, &[transcript(&ledger, K, states)]);
        let failures = verdict.failures.into_iter();
        let failures = failures.map(|one| ((one.session, one.snapshot), one.reason.as_str()));
        let gaps = verdict.not_checked.into_iter();
        let gaps = gaps.map(|one| ((one.session, one.snapshot), one.reason.as_str()));
        (failures.collect::<Vec<_>>(), gaps.collect::<Vec<_>>())
    };
    let linked = agent(1, K);
    let records = [linked.clone(), entry(K, 1), entry(K, 2)];

    let failure = |number, reason| (vec![(about(number), reason)], vec![]);
    let open = |number, reason| (vec![], vec![(about(number), reason)]);
    assert_eq!(judge(&records[..1], &[]), failure(None, "never captured"));
    let purged = [linked.clone(), entry(K, 1), tombstone(K, None)];
    assert_eq!(judge(&purged, &[]), failure(None, "purged"));
    // Entries that replace each other: there is no snapshot, and no tombstone that names one.
    let circle = [
        linked.clone(),
        entry_after(K, 1, &[2]),
        entry_after(K, 2, &[1]),
    ];
    assert_eq!(judge(&circle, &[]), failure(None, "scrubbed"));
    let scrubbed = [linked, entry(K, 1), tombstone(K, Some(1))];
    assert_eq!(judge(&scrubbed, &[]), failure(Some(1), "scrubbed"));

    // Of a diverged session each current snapshot is judged, the one that is shown and the other.
    for (bad, good) in [(1, 2), (2, 1)] {
        let judge = |state| judge(&records, &[(good, S::Here), (bad, state)]);
        assert_eq!(judge(S::Here), (vec![], vec![]));
        assert_eq!(judge(S::Damaged), failure(Some(bad), "damaged"));
        assert_eq!(
            judge(S::NoRemoteHasIt),
            failure(Some(bad), "no remote has it")
        );
        assert_eq!(judge(S::NotHere), open(Some(bad), "not here"));
        assert_eq!(
            judge(S::RemoteNotReached),
            open(Some(bad), "remote not reached")
        );
        assert_eq!(judge(S::NewerFormat), open(Some(bad), "newer format"));
    }
    assert_eq!(judge(&records, &[(1, S::Here)]), open(Some(2), "not here"));
}

// REQ-FORGE-003: a session is judged when a commit that was read whole is linked to it, whatever another one hides.
#[test]
fn transcripts_judges_each_session_of_the_range_once() {
    let ledger = ledger(&[
        agent(1, K),
        agent(2, K),
        agent(2, OTHER),
        // Not in the range, and withdrawn from it.
        agent(3, "codex:elsewhere"),
        agent(2, "codex:withdrawn"),
        void(2, "codex:withdrawn"),
    ]);
    let keys = [K, OTHER, "codex:elsewhere", "codex:withdrawn"];
    let sessions = keys.map(|key| transcript(&ledger, key, &[]));
    let commits = [1, 2].map(|number| in_range(&ledger, number, "subject"));
    let mut commits = range(commits.to_vec());
    let of_range: Vec<&str> = linked_sessions(&commits)
        .into_iter()
        .map(SessionKey::as_str)
        .collect();
    assert_eq!(of_range, [K, OTHER]);
    let failed = |verdict: &Verdict| -> Vec<Option<SessionKey>> {
        let failures = verdict.failures.iter();
        failures.map(|item| item.session.clone()).collect()
    };
    let verdict = transcripts(&commits, &sessions);
    assert_eq!(failed(&verdict), [Some(key(K)), Some(key(OTHER))]);
    assert_eq!((verdict.checked, verdict.not_checked.len()), (2, 0));

    // The second commit is not certain any more: only the first one's session is.
    commits.commits[1].newer_format = true;
    let verdict = transcripts(&commits, &sessions);
    assert_eq!(failed(&verdict), [Some(key(K))]);
    let of_commit = Item {
        commit: Some(commit(2)),
        ..gap(Gap::NewerFormat)
    };
    assert_eq!(verdict.not_checked, from_ref(&of_commit));
    assert_eq!((verdict.checked, verdict.result()), (2, Violated));

    // The queue may hold the capture of the first one.
    commits.queue_not_read = true;
    commits.is_cut = true;
    let verdict = transcripts(&commits, &sessions);
    let waiting = |session| Item {
        session: Some(key(session)),
        ..gap(Gap::QueueNotRead)
    };
    let expected = [
        gap(Gap::RangeIsCut),
        gap(Gap::QueueNotRead),
        of_commit,
        waiting(K),
        waiting(OTHER),
    ];
    assert_eq!(verdict.not_checked, expected);
    assert_eq!(verdict.failures, []);

    // A linked session that nobody describes is not passed over.
    let verdict = transcripts(&range(vec![in_range(&ledger, 1, "s")]), &[]);
    let nothing = Item {
        session: Some(key(K)),
        ..gap(Gap::NotHere)
    };
    assert_eq!(verdict.not_checked, [nothing]);
}

// REQ-FORGE-003
#[test]
fn signed_by_the_outcome_of_each_published_commit() {
    let remote = |name: &str, outcomes: &[Signature]| RemoteLedger {
        remote: name.to_string(),
        history: History::Whole((1..).map(commit).zip(outcomes.iter().copied()).collect()),
    };
    let table = [
        (Signature::Accepted, Holds, None, None),
        (Signature::NotSigned, Violated, Some("not signed"), None),
        (Signature::NotAccepted, Violated, Some("not accepted"), None),
        (
            Signature::CannotVerify,
            NotChecked,
            None,
            Some("cannot verify"),
        ),
    ];
    for (outcome, expected, failure, open) in table {
        let remotes = [
            remote("origin", &[Signature::Accepted, outcome]),
            remote("other", &[Signature::Accepted]),
        ];
        for missing in EVERY {
            // Nothing that is not read of the range has to do with it.
            let commits = range(vec![in_range(&Ledger::new(), 1, &names(K))]);
            let verdict = signed(&without(commits, missing), &remotes);
            assert_eq!(verdict.result(), expected, "{outcome:?}, {missing:?}");
            assert_eq!((verdict.policy, verdict.checked), (Policy::Signed, 3));
            let about = |remote: &Option<String>, commit: &Option<CommitId>| {
                (remote.clone().unwrap(), commit.clone().unwrap())
            };
            let here = ("origin".to_string(), commit(2));
            let failures = verdict.failures.iter();
            let failures = failures.map(|one| {
                assert_eq!(about(&one.remote, &one.ledger_commit), here);
                one.reason.as_str()
            });
            assert_eq!(failures.collect::<Vec<_>>(), Vec::from_iter(failure));
            let gaps = verdict.not_checked.iter().map(|one| {
                assert_eq!(about(&one.remote, &one.ledger_commit), here);
                one.reason.as_str()
            });
            assert_eq!(gaps.collect::<Vec<_>>(), Vec::from_iter(open));
        }
    }

    // Without a ledger of a remote nothing is established.
    let verdict = signed(&range(vec![]), &[]);
    assert_eq!(verdict.not_checked, [gap(Gap::NoRemoteLedger)]);
    assert_eq!((verdict.checked, verdict.result()), (0, NotChecked));
}

// REQ-FORGE-003, REQ-LEDGER-006: what one remote leaves out is neither counted nor wrong there, and is judged for another one.
#[test]
fn signed_asks_nothing_of_a_commit_that_is_left_out() {
    let ledger = |remote: &str, first: Signature| RemoteLedger {
        remote: remote.to_string(),
        history: History::Whole(vec![(commit(2), Signature::Accepted), (commit(1), first)]),
    };
    let origin = ledger("origin", Signature::LeftOut);
    let verdict = signed(&range(vec![]), std::slice::from_ref(&origin));
    assert_eq!((verdict.checked, verdict.result()), (1, Holds));
    let verdict = signed(
        &range(vec![]),
        &[origin, ledger("fork", Signature::NotSigned)],
    );
    assert_eq!((verdict.checked, verdict.result()), (3, Violated));
    let [failure] = &verdict.failures[..] else {
        panic!("{:?}", verdict.failures);
    };
    assert_eq!(failure.remote.as_deref(), Some("fork"));
}

// REQ-FORGE-003: a part of a history gives no verdict, and a list without any commit is not the whole of one.
#[test]
fn signed_does_not_judge_a_history_that_was_not_read() {
    let ledger = |remote: &str, history: History| RemoteLedger {
        remote: remote.to_string(),
        history,
    };
    let bad = vec![(commit(1), Signature::NotSigned)];
    let good = vec![
        (commit(1), Signature::Accepted),
        (commit(2), Signature::Accepted),
    ];
    for history in [History::NotRead, History::Whole(vec![])] {
        let of_remote = Item {
            remote: Some("other".to_string()),
            ..gap(Gap::HistoryNotRead)
        };
        let other = ledger("other", history);
        let remotes = [
            ledger("origin", History::Whole(good.clone())),
            other.clone(),
        ];
        let verdict = signed(&range(vec![]), &remotes);
        assert_eq!(verdict.not_checked, from_ref(&of_remote));
        assert_eq!((verdict.checked, verdict.result()), (2, NotChecked));
        // It hides nothing of another remote, before it or after it.
        let verdict = signed(
            &range(vec![]),
            &[other, ledger("z", History::Whole(bad.clone()))],
        );
        assert_eq!(verdict.not_checked, [of_remote]);
        assert_eq!((verdict.failures.len(), verdict.result()), (1, Violated));
    }
}

// REQ-FORGE-003: a waiting event can link a session to a commit of the range, whatever is known of the others. What is
// wrong with those is a violation all the same.
#[test]
fn transcripts_never_holds_over_an_unread_queue() {
    let queue = gap(Gap::QueueNotRead);
    let judge = |records: &[Record], state: SnapshotState| {
        let ledger = ledger(records);
        let mut commits = range(vec![in_range(&ledger, 1, "subject")]);
        commits.queue_not_read = true;
        transcripts(&commits, &[transcript(&ledger, K, &[(1, state)])])
    };
    // No link at all, a good transcript, a damaged one.
    let verdict = judge(&[], SnapshotState::Here);
    assert_eq!(verdict.not_checked, from_ref(&queue));
    assert_eq!((verdict.checked, verdict.result()), (0, NotChecked));
    let captured = [agent(1, K), entry(K, 1)];
    let verdict = judge(&captured, SnapshotState::Here);
    assert_eq!(verdict.not_checked, from_ref(&queue));
    assert_eq!((verdict.checked, verdict.result()), (1, NotChecked));
    let verdict = judge(&captured, SnapshotState::Damaged);
    assert_eq!(verdict.not_checked, from_ref(&queue));
    assert_eq!((verdict.failures.len(), verdict.result()), (1, Violated));

    let no_commits = Range {
        queue_not_read: true,
        ..range(vec![])
    };
    assert_eq!(transcripts(&no_commits, &[]).not_checked, [queue]);
}

// REQ-FORGE-003, REQ-NFR-007: a record that was not read can withdraw the link, so the session may have no part in the
// range. One commit that was read whole is enough to judge it, whichever comes first.
#[test]
fn a_purged_session_is_judged_through_a_commit_that_was_read_whole() {
    let ledger = ledger(&[agent(1, K), agent(2, K), tombstone(K, None)]);
    let judge = |numbers: &[u8], unread: u8, links: bool| {
        let commits = numbers.iter().map(|number| {
            let mut commit = in_range(&ledger, *number, "subject");
            commit.links_not_read = *number == unread && links;
            commit.newer_format = *number == unread && !links;
            commit
        });
        transcripts(&range(commits.collect()), &[transcript(&ledger, K, &[])])
    };
    for (links, reason) in [(false, Gap::NewerFormat), (true, Gap::LinksNotRead)] {
        let of_commit = Item {
            commit: Some(commit(1)),
            ..gap(reason)
        };
        let verdict = judge(&[1], 1, links);
        assert_eq!((verdict.failures.len(), verdict.result()), (0, NotChecked));
        assert_eq!(verdict.not_checked, from_ref(&of_commit));
        for order in [[1, 2], [2, 1]] {
            let verdict = judge(&order, 1, links);
            let purged = Item {
                session: Some(key(K)),
                ..violation(Violation::Purged)
            };
            assert_eq!(verdict.failures, [purged]);
            assert_eq!(verdict.not_checked, from_ref(&of_commit));
        }
    }
}

// REQ-FORGE-003
#[test]
fn an_empty_range_holds_and_says_that_nothing_was_looked_at() {
    for verdict in [
        linked(&range(vec![]), &[]),
        transcripts(&range(vec![]), &[]),
    ] {
        assert_eq!((verdict.checked, verdict.result()), (0, Holds));
    }
    let cut = Range {
        is_cut: true,
        ..range(vec![])
    };
    assert_eq!(linked(&cut, &[]).result(), NotChecked);
    assert_eq!(transcripts(&cut, &[]).result(), NotChecked);
}

// REQ-FORGE-003: violated, then not checked, then holds.
#[test]
fn the_worst_result_is_that_of_the_document() {
    let of = |result: Outcome| {
        let mut verdict = linked(&range(vec![]), &[]);
        if result != Holds {
            verdict.not_checked = vec![gap(Gap::RangeIsCut)];
        }
        if result == Violated {
            verdict.failures = vec![violation(Violation::NoLink)];
        }
        assert_eq!(verdict.result(), result);
        verdict
    };
    let results = |all: &[Outcome]| outcome(&all.iter().map(|one| of(*one)).collect::<Vec<_>>());
    assert_eq!(results(&[Holds, Holds]), Holds);
    assert_eq!(results(&[Holds, NotChecked, Holds]), NotChecked);
    assert_eq!(results(&[NotChecked, Violated, Holds]), Violated);
    assert_eq!(results(&[Violated, NotChecked]), Violated);
    // No policy at all establishes nothing.
    assert_eq!(results(&[]), NotChecked);
}

// REQ-FORGE-003: the words of FORMATS section 8, and what each policy does not see.
#[test]
fn the_words_are_those_of_the_format() {
    let results = [Holds, Violated, NotChecked].map(Outcome::as_str);
    assert_eq!(results, ["holds", "violated", "not checked"]);
    assert_eq!(
        [Mark::Named, Mark::Address].map(Mark::as_str),
        ["named", "address"]
    );
    let policies = Policy::ALL.map(Policy::as_str);
    assert_eq!(policies, ["linked", "transcripts", "signed"]);
    let violations = [Violation::NoLink, Violation::NoLinkToTheNamedSession];
    let expected = ["no link", "no link to the named session"];
    assert_eq!(violations.map(Violation::as_str), expected);
    let gaps = [
        (Gap::RangeIsCut, "range is cut"),
        (Gap::NewerFormat, "newer format"),
        (Gap::LinksNotRead, "links not read"),
        (Gap::TooManyNamedSessions, "too many named sessions"),
        (Gap::QueueNotRead, "queue not read"),
        (Gap::NoRemoteLedger, "no remote ledger"),
        (Gap::HistoryNotRead, "history not read"),
    ];
    for (gap, words) in gaps {
        assert_eq!(gap.as_str(), words);
    }
}

// REQ-FORGE-003: word for word, because the output has them as they are.
#[test]
fn each_policy_says_what_it_does_not_establish() {
    assert_eq!(
        Policy::Linked.does_not_establish(),
        [
            "`linked` does not see an agent's commit that carries no mark.",
            "A link says that a session was recorded with a commit, not that the session wrote its changes.",
        ]
    );
    assert_eq!(
        Policy::Transcripts.does_not_establish(),
        ["`transcripts` does not compare a transcript with what the agent did."]
    );
    assert_eq!(
        Policy::Signed.does_not_establish(),
        [
            "`signed` is about the signatures on the commits of the published ledger, which Git judges with the keys this user trusts; it does not say that a record is true.",
            "`signed` does not cover a link that is not published yet.",
        ]
    );
}
