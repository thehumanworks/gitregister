//! What `resolve` records and what it leaves out (ARCHITECTURE section 5.7, FORMATS section 8).

use std::collections::BTreeSet;
use std::time::Instant;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::ledger::{Content, Leaf, Ledger, LogicalLink, MODE_FILE, Pair};
use register_core::message::{self, Said};
use register_core::record::{
    Body, Evidence, Forge, Link, LinkKind, Parsed, Record, RecordError, Rewrite, Void, parse,
};
use register_core::resolve::{
    LeftOut, Origin, Reason, Resolution, Statement, gives_candidate, resolve,
};
use register_kernel::sha256::hex_digest;

const A: &str = "codex:a";
const B: &str = "my-agent:b";
const C: &str = "zed:c";

/// The commit that is asked about.
const HERE: u8 = 1;
/// How many links the long range has.
const LINKS: usize = 200_000;
/// When it is asked.
const NOW: u64 = 1_000;

fn commit(number: u8) -> CommitId {
    CommitId::new(&hex_digest(&[number])[..40]).unwrap()
}

fn commits(numbers: &[u8]) -> Vec<CommitId> {
    numbers.iter().map(|number| commit(*number)).collect()
}

fn key(name: &str) -> SessionKey {
    SessionKey::new(name).unwrap()
}

fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn link(of: u8, by: &str, kind: LinkKind, evidence: &[Evidence], origin: Option<u8>) -> Record {
    let (evidence, origin) = (evidence.to_vec(), origin.map(commit));
    let link = Link::new(commit(of), key(by), kind, evidence, origin, vec![], at(5));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn agent(of: u8, by: &str) -> Record {
    link(of, by, LinkKind::Agent, &[Evidence::ToolCommit], None)
}

fn derived(of: u8, by: &str, evidence: Evidence, origin: Option<u8>) -> Record {
    link(of, by, LinkKind::Derived, &[evidence], origin)
}

fn void(of: u8, by: &str) -> Record {
    Record::new(Body::Void(Void::new(commit(of), key(by), at(6)))).unwrap()
}

/// A person links the pair again after the withdrawal.
fn answer(of: u8, by: &str, void: &Record) -> Record {
    let after = vec![void.id().clone()];
    let kind = LinkKind::Manual;
    let link = Link::new(commit(of), key(by), kind, vec![], None, after, at(7));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn ledger(records: &[Record]) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(record.clone()));
    }
    ledger
}

fn said(keys: &[&str]) -> Said {
    let lines = keys.iter().map(|key| format!("Agent-Session: {key}\n"));
    message::read(lines.collect::<String>().as_bytes())
}

fn ask(ledger: &Ledger, said: &Said, statement: Statement<'_>) -> Resolution {
    resolve(ledger, &commit(HERE), said, statement, at(NOW)).unwrap()
}

/// `resolve <commit>`, with the numbers of the commits that have an equal patch.
fn message_says(ledger: &Ledger, keys: &[&str], candidates: &[u8], accept: bool) -> Resolution {
    let candidates = &commits(candidates);
    let statement = Statement::Message { candidates, accept };
    ask(ledger, &said(keys), statement)
}

/// `resolve <commit> --from <range>`.
fn made_from(ledger: &Ledger, keys: &[&str], range: &[u8]) -> Resolution {
    ask(ledger, &said(keys), Statement::Range(&commits(range)))
}

/// A session, its evidence and its origin, as text.
type Line = (String, String, Option<CommitId>);

fn line(session: &str, evidence: &str, origin: Option<u8>) -> Line {
    let (session, evidence) = (session.to_string(), evidence.to_string());
    (session, evidence, origin.map(commit))
}

/// What is written. Each record is one that a reader of the ledger accepts, and says what the observation says.
fn written(resolution: &Resolution) -> Vec<Line> {
    let lines = resolution.written.iter().map(|seen| {
        let record = &seen.record;
        assert_eq!(parse(record.encode()), Ok(Parsed::Known(record.clone())));
        let Body::Link(link) = record.body() else {
            panic!("{record:?}");
        };
        assert_eq!(link.commit(), &commit(HERE));
        assert_eq!(link.session(), &seen.session);
        assert_eq!(link.kind(), LinkKind::Derived);
        assert_eq!(link.evidence(), std::slice::from_ref(&seen.evidence));
        assert_eq!(link.origin(), seen.origin.as_ref());
        assert_eq!(link.at(), at(NOW));
        let session = seen.session.as_str().to_string();
        (session, seen.evidence.tag(), seen.origin.clone())
    });
    lines.collect()
}

/// What is left out, all of it with a session.
fn left_out(resolution: &Resolution) -> Vec<(Line, &'static str)> {
    let lines = resolution.left_out.iter().map(|left| {
        let session = left.session.as_ref().unwrap().as_str().to_string();
        let line = (session, left.evidence.tag(), left.origin.clone());
        (line, left.reason.as_str())
    });
    lines.collect()
}

/// The commits of a list with their sessions.
fn origins(list: &[Origin]) -> Vec<(CommitId, Vec<&str>)> {
    let mut origins = Vec::new();
    for Origin { commit, sessions } in list {
        let keys = sessions.iter().map(SessionKey::as_str).collect();
        origins.push((commit.clone(), keys));
    }
    origins
}

/// The sessions that more commits could give, with the number of those.
fn others(resolution: &Resolution) -> Vec<(&str, usize)> {
    let others = resolution.others.iter();
    others.map(|(key, count)| (key.as_str(), *count)).collect()
}

/// The ledger with what a resolution writes.
fn after(ledger: &Ledger, resolution: &Resolution) -> Ledger {
    let mut ledger = ledger.clone();
    for written in &resolution.written {
        assert!(ledger.insert(written.record.clone()));
    }
    ledger
}

// REQ-LINEAGE-005: the first row of the table. A candidate stays one.
#[test]
fn the_sessions_that_the_message_names_are_written() {
    let ledger = ledger(&[agent(2, C)]);
    let resolution = message_says(&ledger, &[B, A], &[2], false);
    let expected = [line(B, "trailer", None), line(A, "trailer", None)];
    assert_eq!(written(&resolution), expected);
    let not_accepted = (line(C, "patch-id", Some(2)), "candidate not accepted");
    assert_eq!(left_out(&resolution), [not_accepted]);
    let named: Vec<&str> = resolution
        .named
        .iter()
        .map(|one| one.key.as_str())
        .collect();
    assert_eq!(named, [B, A]);
    assert_eq!(origins(&resolution.candidates), [(commit(2), vec![C])]);
    assert_eq!(resolution.from, []);
    assert!(!resolution.may_be_incomplete);
}

// REQ-LINEAGE-003, REQ-LINEAGE-005: the second row. Each session has its own record.
#[test]
fn accepted_candidates_are_written_with_their_origins() {
    let ledger = ledger(&[agent(2, B), agent(2, A), agent(3, A)]);
    let resolution = message_says(&ledger, &[C], &[3, 2], true);
    let expected = [
        line(C, "trailer", None),
        line(A, "patch-id", Some(3)),
        line(B, "patch-id", Some(2)),
    ];
    assert_eq!(written(&resolution), expected);
    assert_eq!(left_out(&resolution), []);
    let candidates = [(commit(3), vec![A]), (commit(2), vec![B])];
    assert_eq!(origins(&resolution.candidates), candidates);
}

// REQ-LINEAGE-003: a commit without a link that counts is no candidate, and neither is the commit itself.
#[test]
fn a_candidate_has_a_link_that_counts() {
    let ledger = ledger(&[agent(HERE, A), agent(2, A), void(2, A), agent(4, B)]);
    let resolution = message_says(&ledger, &[], &[HERE, 2, 3, 4, 4], true);
    assert_eq!(origins(&resolution.candidates), [(commit(4), vec![B])]);
    assert_eq!(written(&resolution), [line(B, "patch-id", Some(4))]);
    assert_eq!(left_out(&resolution), []);
}

// REQ-LINEAGE-003, ARCHITECTURE section 5.7: the copies of one commit would become each other's origin at the second run.
#[test]
fn a_session_that_came_by_an_equal_patch_gives_no_candidate() {
    let copy = |of: u8| derived(of, A, Evidence::PatchId, Some(9));
    let other = |evidence| derived(3, A, evidence, Some(9));
    let withdrawn = void(3, A);
    let forge = Evidence::parse("forge:github:7").unwrap();
    let amended = Evidence::Rewrite(Rewrite::Amend);
    let cases: [(&[Record], &[&str]); 9] = [
        (&[], &[]),
        // From two origins it is still nothing else.
        (&[derived(3, A, Evidence::PatchId, Some(8))], &[]),
        (&[agent(3, B)], &[B]),
        (&[agent(3, A)], &[A]),
        (&[other(Evidence::Range)], &[A]),
        (&[other(forge)], &[A]),
        (&[derived(3, A, Evidence::Trailer, None)], &[A]),
        (
            &[link(3, A, LinkKind::Rewritten, &[amended], Some(8))],
            &[A],
        ),
        // A person said so.
        (&[answer(3, A, &withdrawn), withdrawn.clone()], &[A]),
    ];
    for (more, sessions) in cases {
        let ledger = ledger(&[&[agent(2, A), copy(3)], more].concat());
        let resolution = message_says(&ledger, &[], &[3, 2], true);
        // The third commit has the smaller ID, so it is the candidate when both can be.
        let is_from_third = sessions.contains(&A);
        let mut expected = vec![(commit(3), sessions.to_vec())];
        let mut lines = Vec::from_iter(sessions.iter().map(|key| line(key, "patch-id", Some(3))));
        if !is_from_third {
            expected.push((commit(2), vec![A]));
            lines.push(line(A, "patch-id", Some(2)));
        }
        expected.retain(|(_, sessions)| !sessions.is_empty());
        assert_eq!(origins(&resolution.candidates), expected, "{more:?}");
        assert_eq!(
            others(&resolution),
            if is_from_third { vec![(A, 1)] } else { vec![] }
        );
        assert_eq!(written(&resolution), lines, "{more:?}");
        // A person names the commit here, so whatever it has counts.
        let mut all = BTreeSet::from_iter(sessions.iter().copied());
        all.insert(A);
        let resolution = made_from(&ledger, &[], &[3]);
        let all = Vec::from_iter(all);
        assert_eq!(origins(&resolution.from), [(commit(3), all.clone())]);
        assert_eq!(resolution.written.len(), all.len(), "{more:?}");
    }
}

// REQ-LINEAGE-003, REQ-LINK-004: thirty commits with one patch would get 29 links, then 812 more.
#[test]
fn a_second_run_over_copies_writes_nothing() {
    let all = commits(&Vec::from_iter(1..=30));
    let mut ledger = ledger(&[agent(1, A)]);
    let run = |ledger: &Ledger| {
        let statement = Statement::Message {
            candidates: &all,
            accept: true,
        };
        let of = |id| resolve(ledger, id, &said(&[]), statement, at(NOW)).unwrap();
        let found = all.iter().flat_map(|id| of(id).written);
        Vec::from_iter(found.map(|one| one.record))
    };
    let first = run(&ledger);
    assert_eq!(first.len(), 29);
    for record in first {
        assert!(ledger.insert(record));
    }
    assert_eq!(run(&ledger).len(), 0);
    let pairs = ledger.pairs();
    let giving = pairs.iter().filter(|pair| gives_candidate(pair));
    assert_eq!(Vec::from_iter(giving.map(Pair::commit)), [&commit(1)]);
}

// REQ-LINEAGE-003, REQ-LINK-004, ARCHITECTURE section 5.7: a candidate would add links that say nothing new.
#[test]
fn a_commit_gets_no_candidate_for_a_session_that_it_has() {
    let withdrawn = void(HERE, A);
    let derived = |evidence, origin| derived(HERE, A, evidence, origin);
    let forge = Evidence::parse("forge:github:7").unwrap();
    let amended = [Evidence::Rewrite(Rewrite::Amend)];
    let has: [&[Record]; 9] = [
        &[agent(HERE, A)],
        &[link(
            HERE,
            A,
            LinkKind::Assisted,
            &[Evidence::Files(1)],
            None,
        )],
        &[link(HERE, A, LinkKind::Rewritten, &amended, Some(8))],
        &[link(HERE, A, LinkKind::Manual, &[], None)],
        &[derived(Evidence::Trailer, None)],
        &[derived(forge, Some(8))],
        &[derived(Evidence::Range, Some(8))],
        // From this candidate or from another commit.
        &[derived(Evidence::PatchId, Some(8))],
        &[withdrawn.clone(), answer(HERE, A, &withdrawn)],
    ];
    let others = [agent(2, A), agent(2, B), agent(3, A)];
    for records in has {
        let ledger = ledger(&[records, &others].concat());
        let resolution = message_says(&ledger, &[], &[3, 2], true);
        let expected = [(commit(2), vec![B])];
        assert_eq!(origins(&resolution.candidates), expected, "{records:?}");
        assert_eq!(written(&resolution), [line(B, "patch-id", Some(2))]);
        assert_eq!(left_out(&resolution), [], "{records:?}");
        // A person who names the commits says something of them.
        let from = made_from(&ledger, &[], &[3, 2]).from;
        assert_eq!(
            origins(&from),
            [(commit(3), vec![A]), (commit(2), vec![A, B])]
        );
    }

    // It gets the session from its message in this run.
    let ledger = ledger(&others);
    for accept in [false, true] {
        let resolution = message_says(&ledger, &[A], &[3, 2], accept);
        assert_eq!(origins(&resolution.candidates), [(commit(2), vec![B])]);
        assert_eq!(written(&resolution)[0], line(A, "trailer", None));
        let numbers = (resolution.written.len(), resolution.left_out.len());
        assert_eq!(numbers, if accept { (2, 0) } else { (1, 1) });
    }

    // A withdrawn link is no link, and the line in the message then gives none.
    let hook = agent(HERE, A);
    for records in [vec![withdrawn.clone()], vec![hook, withdrawn]] {
        let ledger = self::ledger(&[&records[..], &others].concat());
        let resolution = message_says(&ledger, &[A], &[3], true);
        assert_eq!(origins(&resolution.candidates), [(commit(3), vec![A])]);
        assert_eq!(written(&resolution), []);
        let left = [line(A, "trailer", None), line(A, "patch-id", Some(3))];
        assert_eq!(left_out(&resolution), left.map(|line| (line, "withdrawn")));
    }
}

// REQ-LINEAGE-003, REQ-LINK-004: three copies whose message kept the line would get 6 links, then 6 more. A fourth, whose
// message lost it, has its session from a commit that a trailer alone links.
#[test]
fn copies_that_name_their_session_are_no_origins_of_each_other() {
    let copies = commits(&[1, 2, 3]);
    let all = commits(&[1, 2, 3, 4, 9]);
    let mut ledger = ledger(&[agent(9, A)]);
    let statement = Statement::Message {
        candidates: &all,
        accept: true,
    };
    let run = |ledger: &Ledger, copy: &CommitId, keys: &[&str]| {
        resolve(ledger, copy, &said(keys), statement, at(NOW)).unwrap()
    };
    for expected in [3, 0] {
        let found = copies
            .iter()
            .flat_map(|copy| run(&ledger, copy, &[A]).written);
        let found = Vec::from_iter(found);
        assert_eq!(found.len(), expected);
        for one in found {
            assert_eq!(one.evidence, Evidence::Trailer);
            assert!(ledger.insert(one.record));
        }
    }

    // The links of the original were never shared.
    let ledger = self::ledger(&[derived(1, A, Evidence::Trailer, None)]);
    let resolution = run(&ledger, &commit(4), &[]);
    assert_eq!(origins(&resolution.candidates), [(commit(1), vec![A])]);
    assert_eq!(resolution.written.len(), 1);
}

// REQ-LINEAGE-003, REQ-LINK-004, ARCHITECTURE section 5.7: of many linked copies each would be an origin, and two clones would
// choose two.
#[test]
fn a_commit_gets_one_candidate_for_each_session() {
    let mut numbers = [2, 3, 4, 5];
    numbers.sort_by_key(|number| commit(*number));
    let [first, second, third, last] = numbers;
    let ledger = ledger(&[
        agent(first, C),
        agent(second, A),
        agent(second, B),
        agent(third, A),
        agent(third, C),
        agent(last, A),
        // Only an equal patch says it of this one, so it is no candidate and none of the others.
        derived(first, A, Evidence::PatchId, Some(last)),
    ]);
    for order in [
        [first, second, third, last],
        [last, third, second, first],
        [third, first, last, second],
    ] {
        for accept in [false, true] {
            let resolution = message_says(&ledger, &[], &order, accept);
            let mut candidates = origins(&resolution.candidates);
            candidates.sort();
            let expected = [(commit(first), vec![C]), (commit(second), vec![A, B])];
            assert_eq!(candidates, expected, "{order:?}");
            assert_eq!(others(&resolution), [(A, 2), (C, 1)]);
            let numbers = (resolution.written.len(), resolution.left_out.len());
            assert_eq!(numbers, if accept { (3, 0) } else { (0, 3) });
        }
        // A person who names the commits takes each of them.
        let resolution = made_from(&ledger, &[], &order);
        assert_eq!(resolution.from.len(), 4);
        assert_eq!(resolution.written.len(), 8 - 1);
        assert_eq!(others(&resolution), []);
    }

    // What the message gives, or a link that counts, needs no candidate and has no others.
    let resolution = message_says(&ledger, &[A], &numbers, true);
    assert_eq!(others(&resolution), [(C, 1)]);
}

// REQ-LINK-004, REQ-NFR-005: thirty copies that a trailer links and thirty without the line would get 435 links.
#[test]
fn copies_of_many_linked_commits_get_one_link_each() {
    let named = commits(&Vec::from_iter(1..=30));
    let all = commits(&Vec::from_iter(1..=60));
    let mut ledger = Ledger::new();
    for expected in [30, 30, 0] {
        let statement = Statement::Message {
            candidates: &all,
            accept: true,
        };
        let of = |id: &CommitId| {
            let keys: &[&str] = if named.contains(id) { &[A] } else { &[] };
            resolve(&ledger, id, &said(keys), statement, at(NOW)).unwrap()
        };
        let found = Vec::from_iter(all.iter().flat_map(|id| of(id).written));
        assert_eq!(found.len(), expected);
        for one in found {
            assert!(ledger.insert(one.record));
        }
    }
    // Every clone chooses the same.
    let origin = named.iter().min();
    for id in all.iter().filter(|id| !named.contains(id)) {
        let pair = ledger.pair(id, &key(A));
        assert_eq!(pair.links().len(), 1);
        assert_eq!(pair.links()[0].origin(), origin);
    }
}

// REQ-LINEAGE-005: the third row. The range says nothing of what the message names.
#[test]
fn a_range_gives_the_sessions_of_its_commits_and_no_named_one() {
    let ledger = ledger(&[agent(2, B), agent(2, A), agent(4, A)]);
    // The third commit has no session. A commit counts once.
    let resolution = made_from(&ledger, &[C, A], &[4, 3, 2, 4]);
    let expected = [
        line(A, "range", Some(4)),
        line(A, "range", Some(2)),
        line(B, "range", Some(2)),
    ];
    assert_eq!(written(&resolution), expected);
    let not_stated = [
        (line(C, "trailer", None), "not stated"),
        (line(A, "trailer", None), "not stated"),
    ];
    assert_eq!(left_out(&resolution), not_stated);
    let from = [(commit(4), vec![A]), (commit(2), vec![A, B])];
    assert_eq!(origins(&resolution.from), from);
    assert_eq!(resolution.candidates, []);
}

// REQ-LINEAGE-005
#[test]
fn a_range_leaves_out_the_commit_itself() {
    let ledger = ledger(&[agent(HERE, B), agent(2, A)]);
    let resolution = made_from(&ledger, &[], &[2, HERE]);
    assert_eq!(written(&resolution), [line(A, "range", Some(2))]);
    let itself = (line(B, "range", Some(HERE)), "is the commit itself");
    assert_eq!(left_out(&resolution), [itself]);

    // Alone in the range it has one item for each session, and no other.
    assert_eq!(made_from(&ledger, &[], &[HERE]).left_out.len(), 1);

    // Without a session there is one item all the same, and it has none.
    let without = ledger_without_session();
    for ledger in [&Ledger::new(), &without] {
        let resolution = made_from(ledger, &[], &[HERE, 2, HERE]);
        let itself = LeftOut {
            session: None,
            evidence: Evidence::Range,
            origin: Some(commit(HERE)),
            reason: Reason::IsTheCommitItself,
        };
        assert_eq!(resolution.left_out, [itself]);
        assert_eq!(resolution.from, []);
    }
    // Beside a commit that has a session too.
    let resolution = made_from(&self::ledger(&[agent(2, A)]), &[], &[HERE, 2]);
    assert_eq!(written(&resolution), [line(A, "range", Some(2))]);
    let without: Vec<_> = resolution.left_out.iter().map(|one| &one.session).collect();
    assert_eq!(without, [&None]);
    // No other commit without a session is an item, and neither is a candidate.
    assert_eq!(made_from(&Ledger::new(), &[], &[2]).left_out, []);
    assert_eq!(
        message_says(&Ledger::new(), &[], &[HERE], true).left_out,
        []
    );
}

/// The commit has a pair, and no link of it counts.
fn ledger_without_session() -> Ledger {
    ledger(&[agent(HERE, B), void(HERE, B)])
}

// REQ-LINK-009, REQ-LINEAGE-005: whether somebody answered the withdrawal or not, and in each of the three ways.
#[test]
fn nothing_is_written_for_a_pair_that_was_withdrawn() {
    let open = void(HERE, A);
    let answered = void(HERE, B);
    let ledger = ledger(&[
        open,
        answered.clone(),
        answer(HERE, B, &answered),
        agent(2, A),
        agent(2, B),
        agent(2, C),
    ]);
    let withdrawn = |evidence: &str, origin: Option<u8>| {
        [A, B].map(|session| (line(session, evidence, origin), "withdrawn"))
    };
    for accept in [false, true] {
        let resolution = message_says(&ledger, &[A, B], &[2], accept);
        let left = left_out(&resolution);
        assert_eq!(left[..2], withdrawn("trailer", None));
        // The commit has the other session, by the word of a person.
        assert_eq!(left[2..3], withdrawn("patch-id", Some(2))[..1]);
        let of_c = line(C, "patch-id", Some(2));
        if accept {
            assert_eq!((written(&resolution), left.len()), (vec![of_c], 3));
        } else {
            assert_eq!(left[3..], [(of_c, "candidate not accepted")]);
            assert_eq!(written(&resolution), []);
        }
        assert_eq!(resolution.named, []);
    }
    let resolution = made_from(&ledger, &[A, B], &[2]);
    let left = left_out(&resolution);
    assert_eq!(left[..2], withdrawn("trailer", None));
    assert_eq!(left[2..], withdrawn("range", Some(2)));
    assert_eq!(written(&resolution), [line(C, "range", Some(2))]);
}

// REQ-LINK-004
#[test]
fn a_second_run_writes_nothing_and_says_so() {
    let ledger = ledger(&[agent(2, B)]);
    let first = message_says(&ledger, &[A], &[2], true);
    let expected = [line(A, "trailer", None), line(B, "patch-id", Some(2))];
    assert_eq!(written(&first), expected);
    let ledger = after(&ledger, &first);
    let [trailer, _] = expected;
    let recorded = [(trailer, "already recorded")];
    for accept in [false, true] {
        let second = message_says(&ledger, &[A], &[2], accept);
        assert_eq!(written(&second), []);
        // The commit has the other session now, so the other commit is no candidate any more.
        assert_eq!(left_out(&second), recorded);
        assert_eq!(second.candidates, []);
    }

    let first = made_from(&ledger, &[], &[2]);
    assert_eq!(written(&first), [line(B, "range", Some(2))]);
    let second = made_from(&after(&ledger, &first), &[], &[2]);
    assert_eq!(written(&second), []);
    let again = (line(B, "range", Some(2)), "already recorded");
    assert_eq!(left_out(&second), [again]);
}

// REQ-LINK-004: an observation is recorded only when its evidence is, for this origin and this session.
#[test]
fn other_evidence_for_the_same_link_is_written() {
    let other_origin = derived(HERE, B, Evidence::Range, Some(3));
    let other_session = derived(HERE, A, Evidence::Range, Some(2));
    let ledger = ledger(&[
        derived(HERE, B, Evidence::PatchId, Some(2)),
        other_origin,
        other_session,
        agent(2, B),
    ]);
    let resolution = made_from(&ledger, &[], &[2]);
    assert_eq!(written(&resolution), [line(B, "range", Some(2))]);
    let pair = after(&ledger, &resolution).pair(&commit(HERE), &key(B));
    let of_origin = |link: &&LogicalLink| link.origin() == Some(&commit(2));
    let links: Vec<_> = pair.links().iter().filter(of_origin).collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].evidence(), [Evidence::PatchId, Evidence::Range]);

    // The line of the message is evidence of its own beside any derived link.
    let resolution = message_says(&ledger, &[B], &[], false);
    assert_eq!(resolution.named, []);
    assert_eq!(written(&resolution), [line(B, "trailer", None)]);
}

// REQ-LINEAGE-002, REQ-LINEAGE-005: the ways of `resolve` are for a pair that no hook and no person linked.
#[test]
fn nothing_is_written_beside_a_link_by_a_hook_or_a_person() {
    let rewrite = [Evidence::Rewrite(Rewrite::Amend)];
    let direct = [
        agent(HERE, A),
        link(HERE, A, LinkKind::Assisted, &[Evidence::Files(1)], None),
        link(HERE, A, LinkKind::Rewritten, &rewrite, Some(9)),
        link(HERE, A, LinkKind::Manual, &[], None),
    ];
    let already = |line: &Line| (line.clone(), "already linked");
    let trailer = line(A, "trailer", None);
    let range = line(A, "range", Some(2));
    for direct in direct {
        // Also when the observation is recorded already.
        let recorded = derived(HERE, A, Evidence::Trailer, None);
        for records in [vec![direct.clone()], vec![direct.clone(), recorded]] {
            let ledger = ledger(&[records, vec![agent(2, A), agent(2, B)]].concat());
            for accept in [false, true] {
                let resolution = message_says(&ledger, &[A], &[2], accept);
                let left = left_out(&resolution);
                assert_eq!(left[..1], [already(&trailer)], "{direct:?}");
                assert_eq!(origins(&resolution.candidates), [(commit(2), vec![B])]);
                let numbers = (resolution.written.len(), left.len());
                assert_eq!(numbers, if accept { (1, 1) } else { (0, 2) });
            }
            let resolution = made_from(&ledger, &[A], &[2]);
            let expected = [already(&trailer), already(&range)];
            assert_eq!(left_out(&resolution), expected, "{direct:?}");
            assert_eq!(written(&resolution), [line(B, "range", Some(2))]);
        }
    }
    // A person took a withdrawal back: the void is the first reason.
    let void = void(HERE, A);
    let ledger = ledger(&[void.clone(), answer(HERE, A, &void)]);
    let resolution = message_says(&ledger, &[A], &[], false);
    assert_eq!(left_out(&resolution), [(trailer, "withdrawn")]);
}

// REQ-LINEAGE-005, REQ-LINK-009: the first reason of the list that holds is said. The commit is in its own range, and its
// pair has a void that a person answered, so the link counts and the session is one of the range.
#[test]
fn the_commit_itself_comes_before_a_withdrawal() {
    let void = void(HERE, A);
    let ledger = ledger(&[void.clone(), answer(HERE, A, &void)]);
    let resolution = made_from(&ledger, &[A], &[HERE]);
    let expected = [
        (line(A, "trailer", None), "withdrawn"),
        (line(A, "range", Some(HERE)), "is the commit itself"),
    ];
    assert_eq!(left_out(&resolution), expected);
}

/// Resolves a range, and holds the time against that of one `look` for each commit of it. A look goes once through all links,
/// or all classes, and is the least that the wrong way does for each commit, or twice that when it stops where it finds the
/// one. So the wrong way takes longer than a quarter of the looks on any machine, and the right one a small part of it.
fn resolved(ledger: &Ledger, range: &[CommitId], look: impl Fn() -> usize) -> Resolution {
    let looks = (0..10).map(|_| {
        let start = Instant::now();
        assert_eq!(look(), 1);
        start.elapsed()
    });
    // The least of ten: whatever else the machine does can only add to one.
    let looks = looks.min().unwrap() * u32::try_from(range.len()).unwrap();
    let start = Instant::now();
    let resolution = ask(ledger, &said(&[]), Statement::Range(range));
    let elapsed = start.elapsed();
    assert!(elapsed < looks / 4, "{elapsed:?}, and the looks {looks:?}");
    resolution
}

/// So many commits, none of them the one that is asked about.
fn many_commits(count: usize) -> Vec<CommitId> {
    let id = |number: usize| CommitId::new(&hex_digest(&number.to_be_bytes())[..40]).unwrap();
    (0..count).map(id).collect()
}

// REQ-LINK-004, REQ-NFR-005: all links of the range are of one pair.
#[test]
fn a_long_range_of_one_session_is_resolved_again_without_a_look_at_each_link_for_each_commit() {
    let range = many_commits(LINKS);
    let mut ledger = Ledger::new();
    for origin in &range {
        let evidence = vec![Evidence::ToolCommit];
        let link = Link::new(
            origin.clone(),
            key(A),
            LinkKind::Agent,
            evidence,
            None,
            vec![],
            at(5),
        );
        assert!(ledger.insert(Record::new(Body::Link(link.unwrap())).unwrap()));
    }
    let look = || range.iter().filter(|one| **one == range[0]).count();
    let first = resolved(&ledger, &range, look);
    assert_eq!((first.written.len(), first.left_out.len()), (LINKS, 0));
    for written in first.written {
        assert!(ledger.insert(written.record));
    }
    let second = resolved(&ledger, &range, look);
    assert_eq!((second.written.len(), second.left_out.len()), (0, LINKS));
    let recorded = |left: &LeftOut| left.reason == Reason::AlreadyRecorded;
    assert!(second.left_out.iter().all(recorded));
}

// REQ-NFR-005, REQ-NFR-007: a remote decides how many classes there are that this version does not know.
#[test]
fn a_long_range_is_resolved_without_a_look_at_each_class_for_each_commit() {
    const COMMITS: usize = 20_000;
    const CLASSES: usize = 20_000;
    let range = many_commits(COMMITS);
    let bytes = br#"{"t":"zeta","v":1}"#;
    let record = hex_digest(bytes);
    let of = |commit: &CommitId, class: usize| {
        let digits = [17_576, 676, 26, 1].map(|unit| char::from(b'a' + (class / unit % 26) as u8));
        let (class, commit) = (digits.iter().collect::<String>(), commit.as_str());
        format!("x{class}/{}/{commit}/{record}", &commit[..2])
    };
    // The commits of the records, by the number of the class.
    let ledger_of = |about: &dyn Fn(usize) -> CommitId| {
        let paths: Vec<String> = (0..CLASSES).map(|class| of(&about(class), class)).collect();
        let known = Ledger::new();
        let format = known.files();
        let records = paths.iter().map(|path| (path.as_str(), &bytes[..]));
        let leaves = format.chain(records).map(|(path, bytes)| Leaf {
            path,
            mode: MODE_FILE,
            content: Content::Bytes(bytes),
        });
        Ledger::read(leaves).unwrap()
    };
    let classes: Vec<String> = (0..CLASSES).map(|class| of(&range[0], class)).collect();
    let look = || classes.iter().filter(|path| **path == classes[0]).count();
    let resolution = resolved(&ledger_of(&|_| commit(2)), &range, look);
    assert!(!resolution.may_be_incomplete);
    let last = |class: usize| match class {
        0 => range[COMMITS - 1].clone(),
        _ => commit(2),
    };
    assert!(resolved(&ledger_of(&last), &range, look).may_be_incomplete);
}

// REQ-NFR-007, REQ-LINEAGE-002: a record that this version cannot read may change any of it, on the commit and on an
// origin, and so may a session that was not read from the message.
#[test]
fn what_was_not_read_makes_the_answer_incomplete() {
    let with_newer = |of: u8| {
        let text = r#"{"t":"zeta","v":1}"#;
        let id = commit(of);
        let path = format!(
            "zeta/{}/{}/{}",
            &id.as_str()[..2],
            id.as_str(),
            hex_digest(text.as_bytes())
        );
        let known = ledger(&[agent(2, A)]);
        let files = known.files().chain([(path.as_str(), text.as_bytes())]);
        let mut files: Vec<_> = files.collect();
        files.sort();
        let leaves = files.into_iter().map(|(path, bytes)| Leaf {
            path,
            mode: MODE_FILE,
            content: Content::Bytes(bytes),
        });
        Ledger::read(leaves).unwrap()
    };
    let ways = |ledger: &Ledger, keys: &[&str]| {
        let message = message_says(ledger, keys, &[2], false);
        let range = made_from(ledger, keys, &[2]);
        (message.may_be_incomplete, range.may_be_incomplete)
    };
    assert_eq!(ways(&with_newer(HERE), &[]), (true, true));
    assert_eq!(ways(&with_newer(2), &[]), (true, true));
    assert_eq!(ways(&with_newer(3), &[]), (false, false));
    // Also when the origin has no session that this version knows of.
    let resolution = made_from(&with_newer(3), &[], &[3]);
    assert_eq!(
        (resolution.from, resolution.may_be_incomplete),
        (vec![], true)
    );

    let keys: Vec<String> = (0..65).map(|number| format!("codex:{number}")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    assert_eq!(ways(&Ledger::new(), &keys[..64]), (false, false));
    assert_eq!(ways(&Ledger::new(), &keys), (true, true));
}

// REQ-LINEAGE-005: a value that no record can hold is an error, and not a link left out in silence.
#[test]
fn an_origin_of_another_length_is_refused() {
    let long = CommitId::new(&hex_digest(b"sha256")).unwrap();
    let kind = LinkKind::Agent;
    let evidence = vec![Evidence::ToolCommit];
    let link = Link::new(long.clone(), key(A), kind, evidence, None, vec![], at(5)).unwrap();
    let ledger = ledger(&[Record::new(Body::Link(link)).unwrap()]);
    let range = [long.clone()];
    let result = resolve(
        &ledger,
        &commit(HERE),
        &said(&[]),
        Statement::Range(&range),
        at(NOW),
    );
    let rule = "the origin must be as long as the commit ID";
    assert_eq!(result, Err(RecordError::Rule(rule)));

    // A repository with SHA-256 has only long ones.
    let here = CommitId::new(&hex_digest(b"other")).unwrap();
    let result = resolve(
        &ledger,
        &here,
        &said(&[B]),
        Statement::Range(&range),
        at(NOW),
    )
    .unwrap();
    assert_eq!((result.written.len(), result.left_out.len()), (1, 1));
}

/// `forge sync` with a request that has these commits.
fn requested(ledger: &Ledger, keys: &[&str], range: &[u8]) -> Resolution {
    let statement = Statement::Request {
        forge: Forge::GitLab,
        number: 7,
        commits: &commits(range),
    };
    ask(ledger, &said(keys), statement)
}

// REQ-LINEAGE-004: each session of each commit of the request, with that commit as origin, and nothing guessed.
#[test]
fn the_commits_of_a_request_give_their_sessions() {
    let ledger = ledger(&[
        agent(2, A),
        agent(2, B),
        agent(3, A),
        // Withdrawn at the origin, so it has no link that counts.
        agent(4, C),
        void(4, C),
        void(HERE, B),
    ]);
    let resolution = requested(&ledger, &[], &[2, 3, 4, 5, 3]);
    let tag = "forge:gitlab:7";
    let expected = [line(A, tag, Some(2)), line(A, tag, Some(3))];
    assert_eq!(written(&resolution), expected);
    let left = resolution.left_out.iter().map(|one| {
        let session = one.session.as_ref().map(SessionKey::as_str);
        assert_eq!(one.evidence.tag(), tag);
        (session, one.origin.clone().unwrap(), one.reason.as_str())
    });
    let expected = [
        (Some(B), commit(2), "withdrawn"),
        (None, commit(4), "no link for the origin"),
        (None, commit(5), "no link for the origin"),
    ];
    assert_eq!(Vec::from_iter(left), expected);
    assert_eq!(resolution.candidates, []);

    // Again: all of it is recorded.
    let again = requested(&after(&ledger, &resolution), &[], &[2, 3]);
    assert_eq!(written(&again), []);
    let reasons = again.left_out.iter().map(|one| one.reason);
    let expected = [
        Reason::AlreadyRecorded,
        Reason::Withdrawn,
        Reason::AlreadyRecorded,
    ];
    assert_eq!(Vec::from_iter(reasons), expected);
}

// REQ-LINEAGE-004: a commit that was pushed as it is, and is among those of its request. No merge made it, so it has nothing
// from the others.
#[test]
fn a_request_that_has_the_commit_itself() {
    let resolution = requested(&ledger(&[agent(2, A)]), &[], &[2, HERE, 3]);
    assert!(resolution.written.is_empty() && resolution.from.is_empty());
    let [left] = &resolution.left_out[..] else {
        panic!("{:?}", resolution.left_out);
    };
    assert_eq!(
        (&left.session, left.reason),
        (&None, Reason::IsTheCommitItself)
    );
    let nothing = requested(&ledger(&[agent(2, A)]), &[], &[]);
    assert!(nothing.written.is_empty() && nothing.left_out.is_empty());
}
