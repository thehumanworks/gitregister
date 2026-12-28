//! A transcript that is not here (ARCHITECTURE section 5.5): whom to ask, what may be kept, and what a clone shows meanwhile.

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SnapshotId};
use register_core::ledger::Ledger;
use register_core::record::{
    Manifest, Provider, Scope, SessionBody, SessionParts, Stats, StatsParts, TranscriptInfo,
};
use register_core::session_tree::SessionTreeProblem;
use register_core::sync::demand::{
    Judgment, Look, Next, Refused, judge, next, older, order, places, refused,
};
use register_kernel::sha256::hex_digest;

use crate::support::{Rng, check};
use crate::world::{commit, key, ledger, newer_entry, purge, scrub, time, with_newer};

const SESSION: &str = "codex:1";

/// A state of a session: a transcript of so many bytes, which replaces some others.
fn state(session: &str, bytes: u64, replaces: &[&Manifest]) -> Manifest {
    let counts = StatsParts {
        prompts: 1,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let session = key(session);
    let replaces = replaces.iter().map(|one| one.snapshot_id().clone());
    let replaces: BTreeSet<SnapshotId> = replaces.collect();
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        parent: None,
        started: None,
        ended: time(bytes),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "x", &hex_digest(&bytes.to_be_bytes())).unwrap(),
        replaces: replaces.into_iter().collect(),
        scope: Scope::Repo,
    });
    Manifest::new(body.unwrap(), None).unwrap()
}

fn entry(manifest: &Manifest) -> register_core::record::Record {
    let body = register_core::record::Body::Session(manifest.entry().clone());
    register_core::record::Record::new(body).unwrap()
}

fn entries(manifests: &[&Manifest]) -> Ledger {
    ledger(&manifests.iter().map(|one| entry(one)).collect::<Vec<_>>())
}

fn name(text: &str) -> RemoteName {
    RemoteName::new(text).unwrap()
}

// REQ-SYNC-007: those whose ledger names the session first, and both groups in the order that was given.
#[test]
fn a_remote_that_knows_the_session_is_asked_first() {
    let of = |remotes: &[(&str, bool)]| {
        let remotes = remotes.iter().map(|(one, knows)| (name(one), *knows));
        let ordered = order(remotes.collect());
        let names = ordered.iter().map(|one| one.as_str().to_string());
        names.collect::<Vec<_>>()
    };
    assert_eq!(of(&[]), [""; 0]);
    assert_eq!(of(&[("a", false), ("b", false)]), ["a", "b"]);
    assert_eq!(
        of(&[("a", false), ("b", true), ("c", false), ("d", true)]),
        ["b", "d", "a", "c"]
    );
}

// REQ-SYNC-007: the session ref of this clone first, then those of the remotes in the order of their names, and no commit twice.
#[test]
fn content_is_read_from_the_own_ref_first() {
    let [a, b, c] = ['a', 'b', 'c'].map(commit);
    let kept = [("origin", &b), ("alpha", &c), ("beta", &a)];
    assert_eq!(places(Some(&a), kept), [&a, &c, &b]);
    assert_eq!(places(None, kept), [&c, &a, &b]);
    assert_eq!(places(None, []), [&a; 0]);
    assert_eq!(places(Some(&a), [("x", &a)]), [&a]);
}

// REQ-SYNC-006, REQ-NFR-008: each word of the closed list, and every problem of a tree has one.
#[test]
fn every_problem_of_a_tree_has_a_word() {
    use SessionTreeProblem as P;
    for (problem, word) in [
        (P::Newer, "newer format"),
        (P::TooLarge, "over a limit"),
        (P::TooManySnapshots, "over a limit"),
        (P::NoFormat, "not a session"),
        (P::BadFormat, "not a session"),
        (P::Mode, "not a session"),
        (P::Shape, "not a session"),
        (P::NoManifest, "not a session"),
        (P::NoTranscript, "not a session"),
        (P::Repeated, "not a session"),
        (P::NotItsId, "wrong manifest"),
        (P::OtherSession, "wrong manifest"),
        (P::Size, "wrong transcript"),
        (P::Hash, "wrong transcript"),
    ] {
        assert_eq!(refused(&problem).as_str(), word, "{problem:?}");
    }
    assert_eq!(Refused::NotInLedger.as_str(), "not in the ledger");
    assert_eq!(Refused::Scrubbed.as_str(), "scrubbed");
}

// REQ-SYNC-006, REQ-PRIV-002, REQ-PRIV-003: a tree is kept only when the ledger describes all of it and removed nothing of it.
#[test]
fn a_tree_is_kept_only_when_the_ledger_describes_all_of_it() {
    let session = key(SESSION);
    let old = state(SESSION, 1, &[]);
    let new = state(SESSION, 2, &[&old]);
    let other = state(SESSION, 3, &[]);
    let known = entries(&[&old, &new]);
    let not_described = Judgment::NotDescribed(Refused::NotInLedger);
    let with = |record| known.merge(&ledger([&record])).unwrap();
    let is_purged = with(purge(SESSION));
    let id = old.snapshot_id().clone();
    let tombstone = register_core::record::Tombstone::new(session.clone(), Some(id), time(9));
    let tombstone = register_core::record::Body::Tombstone(tombstone);
    let is_scrubbed = with(register_core::record::Record::new(tombstone).unwrap());
    let has_newer = with_newer(&known, [&newer_entry(SESSION)]);
    // A tombstone of a snapshot that this tree does not have.
    let of_another = with(scrub(SESSION, 7));
    let nothing = Ledger::new();
    for (what, ledger, tree, expected) in [
        ("the current one", &known, vec![&new], Judgment::Keep),
        ("both", &known, vec![&old, &new], Judgment::Keep),
        ("a replaced one alone", &known, vec![&old], Judgment::Keep),
        ("one unknown", &known, vec![&other], not_described),
        (
            "one unknown beside",
            &known,
            vec![&new, &other],
            not_described,
        ),
        ("no records", &nothing, vec![&new], not_described),
        (
            "records of a newer format",
            &has_newer,
            vec![&other],
            Judgment::NotDescribed(Refused::NewerFormat),
        ),
        (
            "described beside a newer one",
            &has_newer,
            vec![&new],
            Judgment::Keep,
        ),
        ("purged", &is_purged, vec![&new], Judgment::Purged),
        (
            "scrubbed",
            &is_scrubbed,
            vec![&old, &new],
            Judgment::Refused(Refused::Scrubbed),
        ),
        // It goes for the tombstone, whatever else is wrong.
        (
            "scrubbed and unknown",
            &is_scrubbed,
            vec![&old, &other],
            Judgment::Refused(Refused::Scrubbed),
        ),
        ("what is left", &is_scrubbed, vec![&new], Judgment::Keep),
        ("another scrubbed", &of_another, vec![&new], Judgment::Keep),
        (
            "nothing",
            &known,
            vec![],
            Judgment::Refused(Refused::NotASession),
        ),
    ] {
        assert_eq!(judge(ledger, &session, tree), expected, "{what}");
    }
}

// REQ-SYNC-006, FORMATS section 3.3: an entry with the ID of the snapshot that says something else does not describe it.
#[test]
fn an_entry_that_says_something_else_does_not_describe_a_manifest() {
    let session = key(SESSION);
    let one = state(SESSION, 1, &[]);
    let mut like = state(SESSION, 2, &[]).entry().body().clone();
    // The entry of another manifest under the ID of this one.
    let lies = |body: SessionBody| {
        let entry =
            register_core::record::SessionEntry::new(one.snapshot_id().clone(), body).unwrap();
        register_core::record::Record::new(register_core::record::Body::Session(entry)).unwrap()
    };
    let false_one = ledger([&lies(like.clone())]);
    let expected = Judgment::NotDescribed(Refused::NotInLedger);
    assert_eq!(judge(&false_one, &session, [&one]), expected);
    // Beside the right one it does no harm.
    like = state(SESSION, 3, &[]).entry().body().clone();
    let both = ledger([&lies(like), &entry(&one)]);
    assert_eq!(judge(&both, &session, [&one]), Judgment::Keep);
}

// REQ-SYNC-007, DECISIONS D78 point 4: refused only when nothing moved since a look that found it without an entry.
#[test]
fn a_second_look_decides() {
    let look = |ledger: Option<char>, session| Look {
        ledger: ledger.map(commit),
        session: commit(session),
    };
    let before = look(Some('a'), 'b');
    let refuse = Next::Refuse(Refused::NotInLedger);
    let known = (before.clone(), Refused::NotInLedger);
    assert_eq!(next(None, &before), Next::Take);
    assert_eq!(next(Some(&known), &before), refuse);
    assert_eq!(next(Some(&known), &look(Some('c'), 'b')), Next::Take);
    assert_eq!(next(Some(&known), &look(Some('a'), 'c')), Next::Take);
    assert_eq!(next(Some(&known), &look(None, 'b')), Next::Take);
    let without = (look(None, 'b'), Refused::NewerFormat);
    let refuse = Next::Refuse(Refused::NewerFormat);
    assert_eq!(next(Some(&without), &look(None, 'b')), refuse);
}

// REQ-NFR-009, FORMATS section 3.3: which state of its own a clone shows as an older one.
#[test]
fn an_older_state_is_a_replaced_one_that_nobody_removed() {
    let session = key(SESSION);
    let small = state(SESSION, 1, &[]);
    let large = state(SESSION, 5, &[&small]);
    let new = state(SESSION, 4, &[&small, &large]);
    let unknown = state(SESSION, 9, &[]);
    let known = entries(&[&small, &large, &new]);
    let found = |ledger: &Ledger, held: &[&Manifest]| {
        let found = older(ledger, &session, held.iter().copied());
        found.map(|one| one.body().transcript().bytes())
    };
    assert_eq!(found(&known, &[&small]), Some(1));
    // Of several that with the most bytes, whatever the order.
    assert_eq!(found(&known, &[&small, &large]), Some(5));
    assert_eq!(found(&known, &[&large, &small]), Some(5));
    assert_eq!(found(&known, &[]), None);
    // The current one is here, so nothing is older.
    assert_eq!(found(&known, &[&small, &new]), None);
    // What no entry describes is not shown.
    assert_eq!(found(&known, &[&unknown]), None);
    assert_eq!(found(&known, &[&unknown, &small]), Some(1));
    assert_eq!(found(&Ledger::new(), &[&small]), None);
    let tombstone = |snapshot: Option<&Manifest>| {
        let snapshot = snapshot.map(|one| one.snapshot_id().clone());
        let one = register_core::record::Tombstone::new(session.clone(), snapshot, time(9));
        let body = register_core::record::Body::Tombstone(one);
        let one = ledger([&register_core::record::Record::new(body).unwrap()]);
        known.merge(&one).unwrap()
    };
    assert_eq!(found(&tombstone(None), &[&small]), None);
    assert_eq!(found(&tombstone(Some(&large)), &[&small, &large]), Some(1));
    // The newest was scrubbed, so nothing is current, and an older one does not take its place.
    assert_eq!(found(&tombstone(Some(&new)), &[&small]), None);
}

/// A remote and the clones that write to it by the rules, and a clone that asks for the transcript of one session.
#[derive(Debug, Clone)]
struct Honest {
    /// Every state that somebody captured, the later one replacing what its clone knew.
    captured: Vec<Manifest>,
    ledger: Ledger,
    ledger_moves: usize,
    tree: Vec<Manifest>,
    tree_moves: usize,
    /// The two clones that capture: what each knows, and a state whose entry went and whose transcript did not yet.
    known: [Ledger; 2],
    waiting: [Option<Manifest>; 2],
}

/// The commit after so many moves.
fn moved(moves: usize) -> CommitId {
    CommitId::new(&format!("{moves:040x}")).unwrap()
}

impl Honest {
    fn new() -> Honest {
        let nothing = Ledger::new;
        Honest {
            captured: Vec::new(),
            ledger: nothing(),
            ledger_moves: 0,
            tree: Vec::new(),
            tree_moves: 0,
            known: [nothing(), nothing()],
            waiting: [None, None],
        }
    }

    /// A step of a clone that captures and syncs: the entry goes first and the transcript after it, and the tree keeps what the
    /// ledger of the remote calls current (ARCHITECTURE section 5.5, steps 6 and 7).
    fn step(&mut self, rng: &mut Rng) {
        let at = rng.below(2);
        if let Some(sent) = self.waiting[at].take() {
            let state = self.ledger.session(&key(SESSION)).unwrap();
            let is_current = |one: &Manifest| state.current().contains(one.snapshot_id());
            let mut tree = self.tree.clone();
            tree.push(sent);
            tree.retain(is_current);
            if tree != self.tree && !tree.is_empty() {
                (self.tree, self.tree_moves) = (tree, self.tree_moves + 1);
            }
            return;
        }
        self.known[at] = self.known[at].merge(&self.ledger).unwrap();
        let current = self.known[at].session(&key(SESSION));
        let current = current.map(|state| state.current().to_vec());
        let current = current.unwrap_or_default();
        let replaces = self.captured.iter();
        let replaces = replaces.filter(|one| current.contains(one.snapshot_id()));
        let replaces: Vec<&Manifest> = replaces.collect();
        // Whether this clone has the others' states or goes on from its own alone.
        let replaces = &replaces[..rng.below(replaces.len() + 1)];
        let new = state(SESSION, self.captured.len() as u64 + 1, replaces);
        self.known[at].insert(entry(&new));
        self.ledger = self.ledger.merge(&self.known[at]).unwrap();
        self.ledger_moves += 1;
        self.captured.push(new.clone());
        self.waiting[at] = Some(new);
    }

    fn look(&self) -> Look {
        Look {
            ledger: Some(moved(self.ledger_moves)),
            session: moved(self.tree_moves),
        }
    }
}

/// How the clone that asks ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Kept,
    Refused,
    GaveUp,
}

/// Asks as `transcript --fetch` does, while the others work on between any two of its steps. The first look can be one that was
/// torn: the ledger was read before the tree. It gives how often the tree was not described too.
fn asks(remote: &mut Honest, rng: &mut Rng, tries: usize) -> (Ended, usize) {
    let mut own = Ledger::new();
    let (mut undescribed, mut times) = (None, 0);
    for _ in 0..tries {
        let (ledger, seen) = (remote.ledger.clone(), remote.look());
        for _ in 0..rng.below(4) {
            remote.step(rng);
        }
        let look = Look {
            session: remote.look().session,
            ..seen
        };
        own = own.merge(&ledger).unwrap();
        if let Next::Refuse(_) = next(undescribed.as_ref(), &look) {
            return (Ended::Refused, times);
        }
        for _ in 0..rng.below(3) {
            remote.step(rng);
        }
        // A fetch by name brings what is there now.
        if remote.look().session != look.session {
            undescribed = None;
            continue;
        }
        match judge(&own, &key(SESSION), &remote.tree) {
            Judgment::Keep => return (Ended::Kept, times),
            Judgment::NotDescribed(why) => {
                times += 1;
                undescribed = Some((look, why));
            }
            other => panic!("{other:?}"),
        }
    }
    (Ended::GaveUp, times)
}

// REQ-SYNC-007, DECISIONS D78 point 4: whatever others send meanwhile by the rules, what they put there is not refused.
// model: Sharing.NoHonestTranscriptIsRefused
#[test]
fn no_honest_transcript_is_refused() {
    let generate = |rng: &mut Rng, size: usize| {
        let mut remote = Honest::new();
        while remote.tree.is_empty() {
            remote.step(rng);
        }
        for _ in 0..rng.below(size) {
            remote.step(rng);
        }
        (remote, rng.next())
    };
    let seen = std::cell::Cell::new([0usize; 3]);
    check(2_000, 12, generate, |(remote, seed)| {
        let mut remote = remote.clone();
        let (ended, undescribed) = asks(&mut remote, &mut Rng::new(*seed), 5);
        let [kept, gave_up, looked_again] = seen.get();
        let is_kept = usize::from(ended == Ended::Kept);
        seen.set([
            kept + is_kept,
            gave_up + 1 - is_kept,
            looked_again + undescribed,
        ]);
        ended != Ended::Refused
    });
    // The rule is needed: many looks find a tree that the ledger does not describe yet.
    let [kept, gave_up, looked_again] = seen.get();
    assert!(
        kept > 1_000 && gave_up > 0 && looked_again > 100,
        "{kept} {gave_up} {looked_again}"
    );
}

// REQ-SYNC-006: what is kept is described whole, whatever ledger and tree meet.
#[test]
fn what_is_kept_is_described_whole() {
    let generate = |rng: &mut Rng, size: usize| {
        let mut all: Vec<Manifest> = Vec::new();
        for number in 0..size {
            let replaces: Vec<&Manifest> = all.iter().filter(|_| rng.below(3) == 0).collect();
            let new = state(SESSION, number as u64 + 1, &replaces);
            all.push(new);
        }
        let described: Vec<bool> = all.iter().map(|_| rng.below(4) > 0).collect();
        let held: Vec<bool> = all.iter().map(|_| rng.below(2) == 0).collect();
        let scrubbed = (rng.below(3) == 0).then(|| rng.below(size));
        (all, described, held, scrubbed, rng.below(12) == 0)
    };
    check(
        2_000,
        8,
        generate,
        |(all, described, held, scrubbed, is_purged)| {
            let pick = |flags: &Vec<bool>| -> Vec<Manifest> {
                let picked = all.iter().zip(flags).filter(|(_, is_in)| **is_in);
                picked.map(|(one, _)| one.clone()).collect()
            };
            let (described, held) = (pick(described), pick(held));
            let mut known = entries(&described.iter().collect::<Vec<_>>());
            let gone = scrubbed.map(|at| all[at].snapshot_id().clone());
            if let Some(gone) = &gone {
                let one = register_core::record::Tombstone::new(
                    key(SESSION),
                    Some(gone.clone()),
                    time(9),
                );
                let body = register_core::record::Body::Tombstone(one);
                known.insert(register_core::record::Record::new(body).unwrap());
            }
            if *is_purged {
                known.insert(purge(SESSION));
            }
            let may_keep = !is_purged
                && !held.is_empty()
                && held.iter().all(|one| described.contains(one))
                && held
                    .iter()
                    .all(|one| Some(one.snapshot_id()) != gone.as_ref());
            let is_kept = judge(&known, &key(SESSION), &held) == Judgment::Keep;
            // And what is shown as older is one of them that is not current.
            let shown = older(&known, &key(SESSION), &held);
            let state = known.session(&key(SESSION));
            let is_older = shown.is_none_or(|one| {
                let state = state.as_ref().unwrap();
                !is_purged
                    && described.contains(one)
                    && !state.current().contains(one.snapshot_id())
                    && !state.scrubbed().contains(one.snapshot_id())
                    && !state.current().is_empty()
            });
            is_kept == may_keep && is_older
        },
    );
}
