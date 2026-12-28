//! Generated orders of what others do while a key waits, against the promises of the model (`verification/models/sharing/Signing.tla`).
//! A failing order is printed with its steps.

use super::*;
use crate::random::Rng;

/// What happens beside the key: the actions of the model that are not of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A drain adds a session that the remote may have.
    Adds,
    /// The same with one that it may not have.
    AddsPrivate,
    /// What no ref leads to goes from the store.
    Removes,
    /// A session that the remote does not have is purged in this clone.
    PurgesHere,
    /// The one that it has is purged in the other clone, which publishes that.
    PurgesThere,
    /// The other clone publishes a session.
    OthersPublish,
    /// The second session becomes private.
    Private,
    /// The user shares with this remote no more.
    SharesNoMore,
    /// Another command of this clone accepts what the remote has.
    Fetches,
    /// The directory of the run goes.
    LosesDirectory,
    Nothing,
}

use Step::*;

const STEPS: [Step; 11] = [
    Adds,
    AddsPrivate,
    Removes,
    PurgesHere,
    PurgesThere,
    OthersPublish,
    Private,
    SharesNoMore,
    Fetches,
    LosesDirectory,
    Nothing,
];

/// What has happened so far, for the promises.
#[derive(Default)]
struct Past {
    is_purged_here: bool,
    is_purged_there: bool,
    is_private: bool,
    is_shared_no_more: bool,
    /// Whether the key gave a failure in a directory that was there.
    said_no: bool,
    /// The number of the last answer.
    answers: usize,
    /// How many sessions were added.
    added: u64,
}

/// Which steps come before each answer, and the answer.
type Order = Vec<(Vec<Step>, Says)>;

fn order(rng: &mut Rng) -> Order {
    let mut answers = Vec::new();
    for _ in 0..5 {
        let steps = (0..1 + rng.below(2)).map(|_| *rng.pick(&STEPS)).collect();
        let says = [
            Says::Yes,
            Says::Yes,
            Says::Yes,
            Says::No,
            Says::Nothing,
            Says::Rubbish,
        ];
        let says = *rng.pick(&says);
        answers.push((steps, says));
    }
    answers
}

fn act(two: &Two, step: Step, past: &mut Past) {
    match step {
        Adds | AddsPrivate => {
            past.added += 1;
            let session = format!("codex:1{}", past.added);
            two.a.did(&session, "more", 1, "HEAD");
            if step == AddsPrivate {
                does(two, &two.a, &["private", &session]);
            }
        }
        Removes => remove_unreachable(&two.a),
        PurgesHere => {
            add_with_lock(&two.a, vec![tombstone("codex:3", None)]);
            past.is_purged_here = true;
        }
        PurgesThere => {
            add_with_lock(&two.b, vec![tombstone("codex:1", None)]);
            does(two, &two.b, &["sync", "origin"]);
            past.is_purged_there = true;
        }
        OthersPublish => {
            past.added += 1;
            two.b
                .did(&format!("codex:2{}", past.added), "other", 1, "HEAD");
            does(two, &two.b, &["sync", "origin"]);
        }
        Private => {
            does(two, &two.a, &["private", "codex:2"]);
            past.is_private = true;
        }
        SharesNoMore => {
            does(two, &two.a, &["share", "origin", "none"]);
            past.is_shared_no_more = true;
        }
        Fetches => does(two, &two.a, &["fetch", "origin"]),
        LosesDirectory => {
            let _ = fs::remove_dir_all(format!("{}/signing", two.a.register()));
        }
        Nothing => {}
    }
}

/// Runs a `sync` beside this order and checks the promises.
fn holds(git_program: &std::path::Path, order: &Order) {
    let (two, signer) = Two::signing("ledger", git_program);
    // Whatever is published is signed, by whom does not matter here.
    fs::create_dir_all(two.b.dir.at("home")).unwrap();
    let config = fs::read_to_string(two.a.dir.at("home/.gitconfig")).unwrap();
    let without = config.replace(&signer.at("sign"), "ssh-keygen");
    fs::write(two.b.dir.at("home/.gitconfig"), without).unwrap();
    let before = with_another_link(&two);
    two.a.did("codex:2", "two", 1, "HEAD");
    two.a.did("codex:3", "three", 1, "HEAD");
    let mut past = Past::default();
    let machine = Counted::new(&two.a, &two.git).host();
    let ran = signer.run_beside(machine, &["sync", "origin", "--json"], |number| {
        let (steps, says) = &order[number - 1];
        for step in steps {
            // Every command beside the key does what it was asked for: NobodyIsRefusedForAKey.
            act(&two, *step, &mut past);
        }
        past.answers = number;
        // After a no there is no other question: ANoIsHeeded.
        assert!(!past.said_no, "asked again after a failure");
        past.said_no = *says != Says::Yes && !steps.contains(&LosesDirectory);
        *says
    });
    let asked = signer.asked().split_off(1);
    // ARunEnds, OnlyTheKeysFailureIsRemembered.
    assert!(asked.len() <= 5);
    let remembered = past.said_no.then_some("unsigned");
    assert_eq!(two.a.error(), remembered, "{} {}", ran.out, ran.err);
    assert_eq!(ran.status == 2 && remembered.is_some(), past.said_no);
    // NothingUnsignedLands, WhatLandsIsWhole.
    let published = two.published();
    published
        .iter()
        .for_each(|commit| two.is_signed_well(&signer, commit));
    two.remote_is_whole();
    // WhatWasDecidedMeanwhileCounts, WhatWasPurgedMeanwhileIsNotPublished.
    let is_there = |session: &str| !records_of(&two, session).is_empty();
    assert!(!(past.is_purged_here && is_there("codex:3")));
    assert!(!(past.is_private && is_there("codex:2")));
    assert!(!(past.is_shared_no_more && (is_there("codex:2") || is_there("codex:3"))));
    // Without a reason against it everything went, so none of this is true for want of a push.
    let is_done = ran.status == 0 && !past.is_shared_no_more;
    assert_eq!(
        is_there("codex:2"),
        is_done && !past.is_private,
        "{}",
        ran.out
    );
    assert_eq!(is_there("codex:3"), is_done && !past.is_purged_here);
    let new = records_of(&two, "codex:1").len() - before.len();
    assert_eq!(new == 1, is_done && !past.is_purged_there);
    // WhatWasPurgedMeanwhileIsNotTakenBack: what the remote has stays there when this clone comes again.
    let tombstones = |two: &Two| {
        let all = two.records_on_remote().into_iter();
        all.filter(|path| path.starts_with("tombstones/"))
            .collect::<Vec<_>>()
    };
    let before = tombstones(&two);
    signer.says(Says::Yes);
    let again = two.run(&two.a, &["sync", "origin"]);
    assert_eq!(again.status, 0, "{}", again.err);
    assert!(before.iter().all(|path| tombstones(&two).contains(path)));
    // TheSameIsSignedOnce: the same tree on the same parent, but for one whose signature was not made.
    for (at, commit) in asked.iter().enumerate() {
        let is_lost = |at: usize| order[at].0.contains(&LosesDirectory);
        let earlier = asked[..at].iter().enumerate();
        let mut same = earlier.filter(|(at, other)| *other == commit && !is_lost(*at));
        assert!(same.next().is_none(), "signed twice: {commit}");
    }
    // NothingStaysOfAKilledRun, for one that ended by itself.
    assert!(no_directory(&two.a));
}

// REQ-SYNC-005, REQ-LEDGER-004, REQ-PRIV-002, model: Signing (NothingUnsignedLands, WhatLandsIsWhole, WhatWasDecidedMeanwhileCounts,
// WhatWasPurgedMeanwhileIsNotPublished, WhatWasPurgedMeanwhileIsNotTakenBack, NobodyIsRefusedForAKey, OnlyTheKeysFailureIsRemembered,
// ANoIsHeeded, TheSameIsSignedOnce, ARunEnds): each step alone before a signature, and generated orders of several.
#[test]
fn every_order_beside_a_waiting_key_keeps_the_promises() {
    let alone = STEPS.map(|step| {
        let rest = std::iter::repeat_n((vec![Nothing], Says::Yes), 4);
        [(vec![step], Says::Yes)]
            .into_iter()
            .chain(rest)
            .collect::<Order>()
    });
    let generated = (0..15).map(|seed| order(&mut Rng::new(seed)));
    let all: Vec<Order> = alone.into_iter().chain(generated).collect();
    for (at, order) in all.iter().enumerate() {
        // The Gits take turns, so that each has half of them.
        let gits = gits();
        println!("{at}: {order:?}");
        holds(&gits[at % gits.len()], order);
    }
}
