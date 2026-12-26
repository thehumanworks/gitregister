//! How much work an answer takes, which no public function tells.

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::*;
use crate::ids::RecordId;
use crate::record::{
    Link, LinkKind, Provider, Scope, SessionBody, SessionParts, Stats, StatsParts, TranscriptInfo,
};

/// The commit that everything here is about.
fn commit() -> CommitId {
    CommitId::new(&"ab".repeat(20)).unwrap()
}

fn void(session: &SessionKey, at: u64) -> Record {
    let void = crate::record::Void::new(commit(), session.clone(), Time::new(at).unwrap());
    Record::new(Body::Void(void)).unwrap()
}

/// A person links the pair again after this withdrawal.
fn answer(session: &SessionKey, void: &RecordId, at: u64) -> Record {
    let (after, at) = (vec![void.clone()], Time::new(at).unwrap());
    let kind = LinkKind::Manual;
    let link = Link::new(commit(), session.clone(), kind, vec![], None, after, at);
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// The least of ten times: whatever else the machine does can only add to one.
fn quickest(mut work: impl FnMut()) -> Duration {
    let times = (0..10).map(|_| {
        let start = Instant::now();
        work();
        start.elapsed()
    });
    times.min().unwrap()
}

// REQ-LINK-009, REQ-NFR-005: the history of 2,000 pairs of one commit, each withdrawn twice and linked again once, takes one
// look at each withdrawal, and not one for each pair.
#[test]
fn the_withdrawals_of_a_commit_are_read_once() {
    const PAIRS: u64 = 2_000;
    let mut ledger = Ledger::new();
    let keys = (0..PAIRS).map(|number| SessionKey::new(&format!("codex:{number}")).unwrap());
    let keys: Vec<SessionKey> = keys.collect();
    // The earlier one is answered for each second session, and the later one for the others.
    let is_first_answered = |number: u64| number.is_multiple_of(2);
    for (number, key) in (0..).zip(&keys) {
        let [first, second] = [10, 20].map(|at| void(key, at + number));
        let answered = if is_first_answered(number) {
            &first
        } else {
            &second
        };
        ledger.insert(answer(key, answered.id(), 50 + number));
        ledger.insert(first);
        ledger.insert(second);
    }
    let commit = commit();
    let pairs = ledger.pairs_of_commit(&commit);
    assert_eq!(pairs.len(), keys.len());

    let looks = Cell::new(0_u64);
    let voids = voids_of(&ledger, &commit).inspect(|_| looks.set(looks.get() + 1));
    let mut found = withdrawals(voids, &pairs);
    assert_eq!(looks.get(), 2 * PAIRS);
    assert_eq!(found.len(), keys.len());
    // The whole query is not only that helper, and what it reads cannot be counted from outside. So it is held against
    // what one scan for each pair costs, which takes ten times as long here.
    let scans = quickest(|| {
        let looks = pairs.iter().map(|_| voids_of(&ledger, &commit).count());
        assert_eq!(looks.sum::<usize>(), 2 * keys.len() * keys.len());
    });
    let whole = quickest(|| drop(commit_sessions(&ledger, &commit, true)));
    assert!(whole * 2 < scans, "{whole:?}, and the scans {scans:?}");
    let answer = commit_sessions(&ledger, &commit, true);
    assert_eq!(answer.sessions.len(), keys.len());
    for (number, key) in (0..).zip(&keys) {
        let is_first = is_first_answered(number);
        let expected = [(10, is_first), (20, !is_first)].map(|(at, answered)| Withdrawal {
            at: Time::new(at + number).unwrap(),
            answered,
        });
        assert_eq!(found.remove(key).unwrap(), expected);
        let place = answer
            .sessions
            .binary_search_by(|one| one.facts.key.cmp(key));
        let session = &answer.sessions[place.unwrap()];
        assert_eq!(session.withdrawals, expected);
        let open = if is_first { 20 } else { 10 };
        assert_eq!(session.withdrawn, Time::new(open + number));
    }
}

/// An entry of a session that `parent` started.
fn started_by(session: &SessionKey, parent: &SessionKey) -> Record {
    let digest = register_kernel::sha256::hex_digest(session.as_str().as_bytes());
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        session: session.clone(),
        parent: Some(parent.clone()),
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        started: None,
        ended: Time::new(1).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(1, "generic-jsonl", &digest).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let snapshot = SnapshotId::new(&digest).unwrap();
    let entry = SessionEntry::new(snapshot, body.unwrap()).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

// REQ-CAPTURE-010, REQ-NFR-005: how many sessions each of 2,000 started, every one by the one before it, is counted once for the
// list, and not once for each row. How often the list looks at a session cannot be counted from outside, so the time guards it.
#[test]
fn those_that_a_session_started_are_counted_in_one_pass() {
    const SESSIONS: u64 = 2_000;
    let mut ledger = Ledger::new();
    let keys = (0..=SESSIONS).map(|number| SessionKey::new(&format!("codex:{number}")).unwrap());
    let keys: Vec<SessionKey> = keys.collect();
    for pair in keys.windows(2) {
        ledger.insert(started_by(&pair[1], &pair[0]));
    }
    let started = started_sessions(&ledger);
    assert_eq!(started.len() as u64, SESSIONS);
    assert!(started.values().all(|count| *count == 1));
    assert!(!started.contains_key(&keys[keys.len() - 1]));
    // This guards against work for each row that goes through all sessions. The list is held against one bare scan for each
    // session. Right code took 0.2 to 0.35 of the scans, also under load. A list that does such a scan for each row does all
    // that work and its own: 1.3 times the scans when it only scans, 2.6 when it compares the parents, and 50 and more when it
    // counts anew. So the limit is the scans themselves, and a larger factor would let the first two through.
    let scans = quickest(|| {
        let looks = keys
            .iter()
            .map(|_| ledger.records_under("sessions/").count());
        assert_eq!(looks.sum::<usize>(), (keys.len() - 1) * keys.len());
    });
    let whole = quickest(|| drop(session_list(&ledger, &Filter::default())));
    assert!(whole < scans, "{whole:?}, and the scans {scans:?}");
}
