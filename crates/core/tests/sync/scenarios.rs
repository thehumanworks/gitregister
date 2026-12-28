//! The rows of the table "Eligible for R", each as a whole selection.

use std::collections::{BTreeMap, BTreeSet};

use register_core::json;
use register_core::record::{Body, Manifest, Record, derive_prompt, derive_title};
use register_core::sync::commits::Standing::{Elsewhere, Local, Other, Published};
use register_core::sync::{
    Item, Level, Push, SessionPush, State, Tree, Visit, Why, after, session_push, sessions_to_visit,
};

use crate::world::*;

// REQ-SYNC-002, REQ-SYNC-003, REQ-SYNC-004
#[test]
fn a_link_to_a_published_commit_goes_with_its_session() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .local([&link, &entry])
        .here(ROOT, &[1])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![],
    });
}

// REQ-SYNC-002
#[test]
fn with_level_ledger_the_records_go_and_no_content() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .local([&link, &entry])
        .here(ROOT, &[1])
        .answer('a', Published);
    world.clone().level(Level::Ledger).gives(Expected {
        records: vec![&link, &entry],
        ..Expected::default()
    });
    // REQ-SYNC-001
    world.level(Level::None).gives(Expected::default());
}

// REQ-SYNC-002, REQ-PRIV-005: the snapshot that is here has a prompt. With level `ledger` only its entry goes, which holds
// nothing of it, and the manifest that does is not among what goes.
#[test]
fn with_level_ledger_no_prompt_goes() {
    let words = "sentinel words that a person typed";
    let entry = entry(ROOT, 1);
    let Body::Session(described) = entry.body() else {
        panic!("not an entry")
    };
    let (title, prompt) = (derive_title(words), derive_prompt(words));
    let manifest = Manifest::with_prompt(described.body().clone(), title, prompt).unwrap();
    let has_words = |bytes: &[u8]| String::from_utf8_lossy(bytes).contains("sentinel");
    assert!(manifest.prompt().is_some() && has_words(manifest.encode()));
    let entry = Record::new(Body::Session(manifest.entry().clone())).unwrap();
    let link = link('a', ROOT);

    let mut world = World::new().local([&link, &entry]).answer('a', Published);
    let here = [manifest.snapshot_id().clone()].into();
    world.here.insert(key(ROOT).id().clone(), here);
    let all = world.select();
    assert_eq!(all.snapshots.len(), 1);
    assert_eq!(&all.snapshots[0].snapshot, manifest.snapshot_id());

    let world = world.level(Level::Ledger);
    let selection = world.select();
    assert!(selection.snapshots.is_empty() && selection.held.is_empty());
    let sent: Vec<&str> = selection.records.iter().map(|path| path.as_str()).collect();
    let mut expected = [link.path(), entry.path()];
    expected.sort();
    assert_eq!(sent, expected);
    let there = after(&world.remote, &world.local, &selection).unwrap();
    assert_eq!(there.records_under("").count(), 2);
    for (path, stored) in there.records_under("") {
        let bytes = stored.bytes();
        assert!(!has_words(bytes), "{path}");
        let value = json::parse(bytes, json::Limits::TRANSCRIPT_LINE).unwrap();
        assert!(value.get("prompt").is_none() && value.get("title").is_none());
    }
}

// REQ-SYNC-004
#[test]
fn nothing_goes_for_a_commit_that_is_not_published() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new().local([&link, &entry]).here(ROOT, &[1]);
    let expected = || Expected {
        held: vec![
            (of(&link), Why::Unpublished(1)),
            (What::Session(ROOT), Why::Unpublished(1)),
        ],
        ..Expected::default()
    };
    world.clone().answer('a', Local).gives(expected());
    world.clone().answer('a', Other).gives(expected());
    // No answer is not a yes.
    world.gives(expected());
}

// REQ-SYNC-004
#[test]
fn the_number_of_unpublished_commits_counts_each_commit_once() {
    let voided = void('c', ROOT);
    let again = manual('c', ROOT, &voided);
    let records = [
        link('a', ROOT),
        link('b', ROOT),
        link('c', ROOT),
        voided,
        again,
        entry(ROOT, 1),
    ];
    let mut held: Vec<(What, Why)> = records[..5]
        .iter()
        .map(|record| (of(record), Why::Unpublished(1)))
        .collect();
    held.sort_by_key(|(what, _)| match what {
        What::Record(path) => path.clone(),
        _ => unreachable!(),
    });
    held.push((What::Session(ROOT), Why::Unpublished(3)));
    World::new()
        .local(&records)
        .answer('b', Other)
        .gives(Expected {
            held,
            ..Expected::default()
        });
}

// REQ-SYNC-004, REQ-PRIV-004
#[test]
fn a_session_with_pending_work_waits_unless_it_is_allowed() {
    let (published, pending, entry) = (link('a', ROOT), link('b', ROOT), entry(ROOT, 1));
    let unanswered = World::new()
        .local([&published, &pending, &entry])
        .here(ROOT, &[1])
        .answer('a', Published);
    let world = unanswered.clone().answer('b', Local);
    // A commit that nobody asked Git about can be anything, so it holds back like local work.
    for world in [&world, &unanswered] {
        world.gives(Expected {
            records: vec![&published],
            snapshots: vec![],
            held: vec![
                (of(&pending), Why::Unpublished(1)),
                (What::Session(ROOT), Why::PendingWork(1)),
            ],
        });
    }
    world.state(ROOT, State::Allow).gives(Expected {
        records: vec![&published, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![(of(&pending), Why::Unpublished(1))],
    });
}

// REQ-SYNC-004
#[test]
fn work_that_was_published_once_and_is_only_local_now_is_pending() {
    let (first, second, old) = (link('a', ROOT), link('b', ROOT), entry(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let world = World::new()
        .both([&first, &second, &old])
        .local([&new])
        .here(ROOT, &[2])
        .there(ROOT, &[1])
        .answer('a', Local)
        .answer('b', Local);
    world.gives(Expected {
        held: vec![(What::Session(ROOT), Why::PendingWork(2))],
        ..Expected::default()
    });
}

// REQ-SYNC-004
#[test]
fn dropped_work_is_not_pending() {
    let (published, dropped, entry) = (link('a', ROOT), link('b', ROOT), entry(ROOT, 1));
    let world = World::new()
        .local([&published, &dropped, &entry])
        .here(ROOT, &[1])
        .answer('a', Published)
        .answer('b', Other);
    world.gives(Expected {
        records: vec![&published, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![(of(&dropped), Why::Unpublished(1))],
    });
}

// REQ-PRIV-004
#[test]
fn nothing_of_a_private_session_goes() {
    let (link, entry, scrub) = (link('a', ROOT), entry(ROOT, 1), scrub(ROOT, 1));
    let world = World::new()
        .local([&link, &entry])
        .here(ROOT, &[1])
        .answer('a', Published)
        .state(ROOT, State::Never);
    world.gives(Expected {
        held: vec![
            (of(&link), Why::Private),
            (What::Session(ROOT), Why::Private),
        ],
        ..Expected::default()
    });
    // The remote knows nothing of the session, so there is nothing to remove there.
    world.local([&scrub]).gives(Expected {
        held: vec![
            (of(&link), Why::Private),
            (What::Session(ROOT), Why::Private),
        ],
        ..Expected::default()
    });
}

/// What the push does for `ROOT` after the selected records are on the remote, where the ref holds `there`.
fn push_after(world: &World, there: &[usize]) -> Push {
    let selection = world.select();
    let ledger = after(&world.remote, &world.local, &selection).unwrap();
    let refs = BTreeMap::from([(key(ROOT).id().clone(), Some(ids(there)))]);
    let visit = Visit {
        ledger: &ledger,
        known: &world.local,
        selection: &selection,
        refs: &refs,
    };
    if sessions_to_visit(&visit).is_empty() {
        return Push::Nothing;
    }
    let sent = selection.snapshots.iter();
    session_push(&SessionPush {
        session: &key(ROOT),
        ledger: &ledger,
        known: &world.local,
        tree: &Tree::Holds(ids(there)),
        selected: &sent.map(|one| one.snapshot.clone()).collect(),
        not_moved: false,
    })
}

// REQ-PRIV-003, REQ-PRIV-004
#[test]
fn a_scrub_of_a_private_session_removes_what_was_published_and_shares_nothing() {
    let (link, old, gone) = (link('a', ROOT), entry(ROOT, 1), scrub(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let other = entry(ROOT, 3);
    let world = World::new()
        .both([&link, &old])
        .local([&gone, &new])
        .here(ROOT, &[2])
        .there(ROOT, &[1])
        .answer('a', Published)
        .state(ROOT, State::Never);
    let expected = || Expected {
        records: vec![&gone],
        snapshots: vec![],
        held: vec![(What::Session(ROOT), Why::Private)],
    };
    world.gives(expected());
    assert_eq!(push_after(&world, &[1]), Push::Delete);
    // Another snapshot that was published and is current stays, and the new one does not join it.
    let world = world.both([&other]).there(ROOT, &[1, 3]);
    world.gives(expected());
    let left = Push::Write {
        snapshots: vec![snapshot(3)],
        new: vec![],
        over_invalid: false,
    };
    assert_eq!(push_after(&world, &[1, 3]), left);
}

// REQ-PRIV-002, REQ-PRIV-004
#[test]
fn a_purge_of_a_private_session_removes_what_was_published() {
    let (link, entry, purge) = (link('a', ROOT), entry(ROOT, 1), purge(ROOT));
    let world = World::new()
        .both([&link, &entry])
        .local([&purge])
        .there(ROOT, &[1])
        .answer('a', Published)
        .state(ROOT, State::Never);
    world.gives(Expected {
        records: vec![&purge],
        ..Expected::default()
    });
    assert_eq!(push_after(&world, &[1]), Push::Delete);
}

// REQ-PRIV-004
#[test]
fn a_private_session_with_nothing_to_remove_is_not_touched_on_the_remote() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&link, &entry])
        .there(ROOT, &[1])
        .state(ROOT, State::Never);
    world.gives(Expected::default());
    assert_eq!(push_after(&world, &[1]), Push::Nothing);
}

// REQ-PRIV-004
#[test]
fn an_entry_that_was_published_does_not_carry_the_content_of_a_session_that_is_private_now() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&link, &entry])
        .here(ROOT, &[1])
        .answer('a', Published)
        .state(ROOT, State::Never);
    world.gives(Expected {
        held: vec![(What::Session(ROOT), Why::Private)],
        ..Expected::default()
    });
    // With level `ledger` nothing is missing on the remote.
    world.level(Level::Ledger).gives(Expected::default());
}

// REQ-PRIV-004
#[test]
fn a_session_of_mixed_scope_waits_until_it_is_allowed() {
    let link = link('a', ROOT);
    let old = Entry::new(ROOT, 1).mixed().record();
    let new = Entry::new(ROOT, 2).replacing(1).record();
    for records in [vec![&link, &old], vec![&link, &old, &new]] {
        let last = records.len() - 1;
        let world = World::new()
            .local(records.iter().copied())
            .here(ROOT, &[last])
            .answer('a', Published);
        world.gives(Expected {
            held: vec![
                (of(&link), Why::MixedScope),
                (What::Session(ROOT), Why::MixedScope),
            ],
            ..Expected::default()
        });
        world.state(ROOT, State::Allow).gives(Expected {
            records,
            snapshots: vec![(ROOT, last, 100 * last as u64, last as u64)],
            held: vec![],
        });
    }
}

// REQ-SYNC-004, REQ-PRIV-004
#[test]
fn a_sub_session_goes_with_its_root() {
    let (link, root) = (link('a', ROOT), entry(ROOT, 1));
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let world = World::new()
        .local([&link, &root, &sub])
        .here(ROOT, &[1])
        .here(SUB, &[2])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &root, &sub],
        snapshots: vec![(ROOT, 1, 100, 1), (SUB, 2, 200, 2)],
        held: vec![],
    });
    world.clone().state(ROOT, State::Never).gives(Expected {
        held: vec![
            (of(&link), Why::Private),
            (What::Session(ROOT), Why::Private),
            (What::Session(SUB), Why::Private),
        ],
        ..Expected::default()
    });
    world.state(SUB, State::Never).gives(Expected {
        records: vec![&link, &root],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![(What::Session(SUB), Why::Private)],
    });
}

// REQ-PRIV-004
#[test]
fn an_allowed_sub_session_does_not_go_by_the_link_of_a_private_root() {
    let (link, root) = (link('a', ROOT), entry(ROOT, 1));
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let world = World::new()
        .local([&link, &root, &sub])
        .here(SUB, &[2])
        .state(ROOT, State::Never)
        .state(SUB, State::Allow);
    // Publishing the commit would change nothing, so the reason is not the commit.
    for standing in [Published, Local, Other] {
        world.clone().answer('a', standing).gives(Expected {
            held: vec![
                (of(&link), Why::Private),
                (What::Session(ROOT), Why::Private),
                (What::Session(SUB), Why::NoLinkShared),
            ],
            ..Expected::default()
        });
    }
}

// REQ-SYNC-004
#[test]
fn a_sub_session_waits_for_the_pending_work_of_every_session_above_it() {
    let links = [link('a', ROOT), link('b', SUB)];
    let root = entry(ROOT, 1);
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let deep = Entry::new(DEEP, 3).under(SUB).record();
    let world = World::new()
        .local(&links)
        .local([&root, &sub, &deep])
        .here(DEEP, &[3])
        .answer('a', Local)
        .answer('b', Published);
    world.gives(Expected {
        records: vec![&links[1]],
        snapshots: vec![],
        held: vec![
            (of(&links[0]), Why::Unpublished(1)),
            (What::Session(DEEP), Why::PendingWork(1)),
            (What::Session(ROOT), Why::Unpublished(1)),
            (What::Session(SUB), Why::PendingWork(1)),
        ],
    });
}

// REQ-SYNC-004, REQ-LINK-009: to a remote that has no link of the pair a withdrawal goes like the link would.
#[test]
fn a_void_goes_when_its_commit_is_published() {
    let (link, void) = (link('a', ROOT), void('a', ROOT));
    let alone = World::new().local([&link, &void]);
    alone.clone().answer('a', Published).gives(Expected {
        records: vec![&link, &void],
        ..Expected::default()
    });
    let unpublished = Why::Unpublished(1);
    let held = [&link, &void].map(|one| (of(one), unpublished));
    alone.answer('a', Local).gives(Expected {
        held: held.into(),
        ..Expected::default()
    });
}

// REQ-SYNC-004, REQ-LINK-009: a correction arrives where the link did, wherever the commit is now.
#[test]
fn a_void_of_a_pair_that_the_remote_has_always_goes() {
    let (link, void) = (link('a', ROOT), void('a', ROOT));
    let shared = World::new().both([&link]).local([&void]);
    let goes = || Expected {
        records: vec![&void],
        ..Expected::default()
    };
    for standing in [Published, Local, Other, Elsewhere] {
        shared.clone().answer('a', standing).gives(goes());
    }
    shared.clone().gives(goes());
    // REQ-PRIV-004: it shares nothing that the remote does not have.
    shared.clone().state(ROOT, State::Never).gives(goes());
    let mixed = Entry::new(ROOT, 1).mixed().record();
    let not_allowed = (What::Session(ROOT), Why::MixedScope);
    shared.clone().both([&mixed]).gives(Expected {
        held: vec![not_allowed],
        ..goes()
    });
    // It is withdrawn there already, and withdrawn here once more.
    let again = by_hand('a', ROOT);
    let other = World::new().both([&again]).local([&void]);
    other.gives(goes());
    // After a purge nothing goes but the tombstone.
    let purge = purge(ROOT);
    shared.local([&purge]).gives(Expected {
        records: vec![&purge],
        held: vec![(of(&void), Why::Purged)],
        ..Expected::default()
    });
    // The remote has a link of another commit, and of another session: neither is this pair.
    let other = World::new()
        .both([
            &crate::world::link('b', ROOT),
            &crate::world::link('a', OTHER),
        ])
        .local([&link, &void]);
    let held = [&link, &void].map(|one| (of(one), Why::Unpublished(1)));
    other.gives(Expected {
        held: held.into(),
        ..Expected::default()
    });
}

// REQ-SYNC-004, REQ-LINK-009, REQ-PRIV-004: a link that is made again after its withdrawal goes where that went, unless the
// session is private; and what it says there shares the entry of the session as any link does.
#[test]
fn a_link_of_a_pair_that_the_remote_has_goes_unless_the_session_is_private() {
    let (first, void) = (link('a', ROOT), void('a', ROOT));
    let again = manual('a', ROOT, &void);
    let entry = entry(ROOT, 1);
    let withdrawn = World::new().both([&first, &void]).local([&again, &entry]);
    for standing in [Published, Other] {
        withdrawn.clone().answer('a', standing).gives(Expected {
            records: vec![&again, &entry],
            held: vec![(What::Snapshot(ROOT, 1), Why::NoContentHere)],
            ..Expected::default()
        });
    }
    // It is work of the session again, and that is pending.
    withdrawn.clone().answer('a', Local).gives(Expected {
        records: vec![&again],
        held: vec![(What::Session(ROOT), Why::PendingWork(1))],
        ..Expected::default()
    });
    withdrawn.state(ROOT, State::Never).gives(Expected {
        held: vec![
            (of(&again), Why::Private),
            (What::Session(ROOT), Why::Private),
        ],
        ..Expected::default()
    });
}

// REQ-SYNC-004: work that only another remote has holds back like work on a local branch, and has a reason of its own.
#[test]
fn work_that_only_another_remote_has_is_pending() {
    let (shared, fork) = (link('a', ROOT), link('b', ROOT));
    let (entry, sub) = (entry(ROOT, 1), Entry::new(SUB, 2).under(ROOT).record());
    let world = World::new()
        .both([&shared])
        .local([&fork, &entry, &sub])
        .answer('a', Published)
        .answer('b', Elsewhere);
    let selection = world.select();
    let is_elsewhere = [ROOT, SUB].map(|one| (key(one), BTreeSet::from([commit('b')])));
    assert_eq!(selection.elsewhere, BTreeMap::from(is_elsewhere));
    world.gives(Expected {
        held: vec![
            (of(&fork), Why::Unpublished(1)),
            (What::Session(ROOT), Why::PendingElsewhere(1)),
            (What::Session(SUB), Why::PendingElsewhere(1)),
        ],
        ..Expected::default()
    });
    // A commit on a local branch says it all, and then no branch is named.
    let both = world.clone().local([&link('c', ROOT)]).answer('c', Local);
    let selection = both.select();
    assert_eq!(selection.elsewhere, BTreeMap::new());
    let reasons = selection.held.iter().filter_map(|held| match held.what {
        Item::Session(_) => Some(held.why),
        _ => None,
    });
    assert_eq!(reasons.collect::<Vec<_>>(), [Why::PendingWork(2); 2]);
    let allowed = world.clone().state(ROOT, State::Allow).select();
    assert_eq!(allowed.records.len(), 2);
    assert_eq!(allowed.elsewhere, BTreeMap::new());
    assert_eq!(world.answer('b', Published).select().records.len(), 3);
}

// REQ-SYNC-003, REQ-SYNC-007: of a transcript that others captured nothing is said, because nobody looked at what the remote
// has of it. Where the remote has no ref of the session, it is said that the transcript is not here.
#[test]
fn of_a_ref_that_was_not_looked_at_nothing_is_said() {
    let world = World::new()
        .both([&link('a', ROOT), &entry(ROOT, 1)])
        .answer('a', Published);
    let not_here = || Expected {
        held: vec![(What::Snapshot(ROOT, 1), Why::NoContentHere)],
        ..Expected::default()
    };
    world.gives(not_here());
    world.clone().tree(ROOT, Tree::Absent).gives(not_here());
    let unread = world.tree(ROOT, Tree::Unread);
    unread.gives(Expected::default());
    // Its records go all the same.
    let newer = Entry::new(ROOT, 2).replacing(1).record();
    unread.clone().local([&newer]).gives(Expected {
        records: vec![&newer],
        ..Expected::default()
    });
    // What is held back for another reason is said.
    unread
        .state(ROOT, State::Never)
        .local([&newer])
        .gives(Expected {
            held: vec![(What::Session(ROOT), Why::Private)],
            ..Expected::default()
        });
}

// REQ-SYNC-004, REQ-LINK-009
#[test]
fn a_withdrawn_link_shares_no_session_and_holds_none_back() {
    let (shared, withdrawn, void) = (link('a', ROOT), link('b', ROOT), void('b', ROOT));
    let entry = entry(ROOT, 1);
    // The commit of the withdrawn link is pending, but no longer work of the session.
    let world = World::new()
        .local([&shared, &withdrawn, &void, &entry])
        .here(ROOT, &[1])
        .answer('a', Published)
        .answer('b', Local);
    world.gives(Expected {
        records: vec![&shared, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![
            (of(&withdrawn), Why::Unpublished(1)),
            (of(&void), Why::Unpublished(1)),
        ],
    });
    // It is published and all that the session has.
    let world = World::new()
        .both([&withdrawn])
        .local([&void, &entry])
        .here(ROOT, &[1])
        .answer('b', Published);
    world.gives(Expected {
        records: vec![&void],
        snapshots: vec![],
        held: vec![(What::Session(ROOT), Why::NoLinkShared)],
    });
}

// REQ-SYNC-004, REQ-LINK-009: the link that answers the void goes where the void is, and shares the session there as any link
// that may go does.
#[test]
fn a_link_that_answers_a_void_shares_the_session_where_the_void_is() {
    let (old, void, entry) = (link('a', ROOT), void('a', ROOT), entry(ROOT, 1));
    let again = manual('a', ROOT, &void);
    let world = World::new()
        .both([&old, &void])
        .local([&again, &entry])
        .here(ROOT, &[1])
        .answer('a', Other);
    world.gives(Expected {
        records: vec![&again, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![],
    });
}

// REQ-SYNC-004
#[test]
fn a_link_on_the_remote_shares_the_session_also_when_its_commit_is_gone() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&link])
        .local([&entry])
        .here(ROOT, &[1])
        .answer('a', Other);
    world.gives(Expected {
        records: vec![&entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![],
    });
}

// REQ-PRIV-002, REQ-PRIV-004
#[test]
fn of_a_purged_session_only_the_tombstone_goes_and_only_where_the_session_is_known() {
    let (link, entry, purge) = (link('a', ROOT), entry(ROOT, 1), purge(ROOT));
    let known = World::new()
        .both([&link, &entry])
        .local([&purge])
        .here(ROOT, &[1])
        .answer('a', Published);
    known.gives(Expected {
        records: vec![&purge],
        ..Expected::default()
    });
    let later = Entry::new(ROOT, 2).record();
    known.local([&later]).gives(Expected {
        records: vec![&purge],
        snapshots: vec![],
        held: vec![(What::Session(ROOT), Why::Purged)],
    });
    let unknown = World::new()
        .local([&link, &entry, &purge])
        .here(ROOT, &[1])
        .answer('a', Published);
    unknown.gives(Expected {
        held: vec![(of(&link), Why::Purged), (What::Session(ROOT), Why::Purged)],
        ..Expected::default()
    });
}

// REQ-PRIV-002
#[test]
fn any_record_on_the_remote_brings_the_tombstone() {
    let purge = purge(ROOT);
    let others = [
        link('a', ROOT),
        void('a', ROOT),
        entry(ROOT, 1),
        scrub(ROOT, 1),
    ];
    for other in &others {
        World::new().both([other]).local([&purge]).gives(Expected {
            records: vec![&purge],
            ..Expected::default()
        });
    }
    let world = World::new().newer_both(&newer_entry(ROOT)).local([&purge]);
    world.gives(Expected {
        records: vec![&purge],
        ..Expected::default()
    });
    let world = World::new().both([&link('a', OTHER)]).local([&purge]);
    world.gives(Expected {
        held: vec![(What::Session(ROOT), Why::Purged)],
        ..Expected::default()
    });
}

// REQ-PRIV-002
#[test]
fn a_purge_holds_back_what_the_session_started() {
    let (own, root, purge) = (link('a', SUB), entry(ROOT, 1), purge(ROOT));
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let world = World::new()
        .local([&own, &root, &sub, &purge])
        .here(SUB, &[2])
        .answer('a', Published);
    world.gives(Expected {
        held: vec![
            (of(&own), Why::Purged),
            (What::Session(ROOT), Why::Purged),
            (What::Session(SUB), Why::Purged),
        ],
        ..Expected::default()
    });
}

// REQ-PRIV-003
#[test]
fn a_scrubbed_snapshot_goes_as_an_entry_with_its_tombstone_and_without_content() {
    let (link, old, gone) = (link('a', ROOT), entry(ROOT, 1), scrub(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let world = World::new()
        .local([&link, &old, &gone, &new])
        .here(ROOT, &[1, 2])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &old, &gone, &new],
        snapshots: vec![(ROOT, 2, 200, 2)],
        held: vec![],
    });
}

// REQ-PRIV-003, REQ-SYNC-004
#[test]
fn a_tombstone_waits_with_its_entry() {
    let (pending, root) = (link('a', ROOT), entry(ROOT, 1));
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let gone = scrub(SUB, 2);
    let world = World::new()
        .both([&pending, &root])
        .there(ROOT, &[1])
        .local([&sub, &gone])
        .answer('a', Local);
    world.gives(Expected {
        held: vec![(What::Session(SUB), Why::PendingWork(1))],
        ..Expected::default()
    });
}

// REQ-PRIV-003, REQ-PRIV-004
#[test]
fn a_tombstone_reaches_a_remote_that_knows_a_session_which_is_held_back_now() {
    let (link, old, gone) = (link('a', ROOT), entry(ROOT, 1), scrub(ROOT, 1));
    let mixed = Entry::new(ROOT, 2).mixed().replacing(1).record();
    let world = World::new()
        .both([&link, &old])
        .local([&gone, &mixed])
        .here(ROOT, &[2])
        .there(ROOT, &[1])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&gone],
        snapshots: vec![],
        held: vec![(What::Session(ROOT), Why::MixedScope)],
    });
}

// REQ-NFR-007
#[test]
fn a_record_of_unknown_format_is_never_selected() {
    let newer = newer_link('a');
    let world = World::new().newer_local(&newer).answer('a', Published);
    for level in [Level::Ledger, Level::All] {
        world.clone().level(level).gives(Expected {
            held: vec![(What::Record(newer.0.clone()), Why::UnknownFormat)],
            ..Expected::default()
        });
    }
    World::new().newer_both(&newer).gives(Expected::default());
}

// REQ-NFR-007
#[test]
fn the_content_of_a_session_with_a_record_of_unknown_format_is_held_back() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    for newer in [newer_entry(ROOT), newer_tombstone(ROOT)] {
        let world = World::new()
            .local([&link, &entry])
            .newer_local(&newer)
            .here(ROOT, &[1])
            .answer('a', Published);
        let record = (What::Record(newer.0.clone()), Why::UnknownFormat);
        world.gives(Expected {
            records: vec![&link, &entry],
            snapshots: vec![],
            held: vec![record.clone(), (What::Session(ROOT), Why::UnknownFormat)],
        });
        // The level holds the content back already.
        world.level(Level::Ledger).gives(Expected {
            records: vec![&link, &entry],
            snapshots: vec![],
            held: vec![record],
        });
        // Also when the remote has the record.
        let world = World::new()
            .both([&link, &entry])
            .newer_both(&newer)
            .here(ROOT, &[1])
            .answer('a', Published);
        world.gives(Expected {
            held: vec![(What::Session(ROOT), Why::UnknownFormat)],
            ..Expected::default()
        });
    }
}

// REQ-NFR-007
#[test]
fn a_record_of_unknown_format_holds_back_no_other_session() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&link, &entry])
        .newer_both(&newer_entry(OTHER))
        .newer_both(&newer_link('a'))
        .here(ROOT, &[1])
        .answer('a', Published);
    world.gives(Expected {
        snapshots: vec![(ROOT, 1, 100, 1)],
        ..Expected::default()
    });
}

// REQ-SYNC-003
#[test]
fn a_snapshot_with_two_different_entries_is_not_sent() {
    let (link, one) = (link('a', ROOT), entry(ROOT, 1));
    let mut two = Entry::new(ROOT, 1);
    two.bytes = 7;
    let two = two.record();
    let world = World::new()
        .local([&link, &one, &two])
        .here(ROOT, &[1])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &one, &two],
        snapshots: vec![],
        held: vec![(What::Snapshot(ROOT, 1), Why::Conflict)],
    });
    let world = World::new().both([&link, &one, &two]).there(ROOT, &[1]);
    world.gives(Expected::default());
}

// REQ-SYNC-003
#[test]
fn an_entry_goes_also_when_the_content_is_not_here() {
    let (link, one, two) = (link('a', ROOT), entry(ROOT, 1), entry(ROOT, 2));
    let world = World::new()
        .local([&link, &one, &two])
        .here(ROOT, &[2])
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &one, &two],
        snapshots: vec![(ROOT, 2, 200, 2)],
        held: vec![(What::Snapshot(ROOT, 1), Why::NoContentHere)],
    });
}

// REQ-SYNC-003
#[test]
fn a_remote_that_has_everything_gets_nothing() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&link, &entry])
        .here(ROOT, &[1])
        .there(ROOT, &[1])
        .answer('a', Published);
    world.gives(Expected::default());
}

// REQ-PRIV-002
#[test]
fn what_only_the_remote_ledger_says_counts_too() {
    // The merge of step 4 brings it to the local ledger. A caller that left it out must not publish more for it.
    let (link, entry, purge) = (link('a', ROOT), entry(ROOT, 1), purge(ROOT));
    let mut world = World::new()
        .local([&link, &entry])
        .here(ROOT, &[1])
        .answer('a', Published);
    world.remote = ledger([&purge]);
    world.gives(Expected {
        held: vec![(of(&link), Why::Purged), (What::Session(ROOT), Why::Purged)],
        ..Expected::default()
    });
}

// REQ-SYNC-003
#[test]
fn the_order_is_by_path_then_by_session_key_then_by_snapshot() {
    let links = [link('b', ROOT), link('a', OTHER)];
    let entries = [
        entry(OTHER, 5),
        entry(OTHER, 4),
        entry(ROOT, 3),
        entry(ROOT, 9),
    ];
    let world = World::new()
        .local(&links)
        .local(&entries)
        .here(OTHER, &[5, 4])
        .here(ROOT, &[3])
        .answer('a', Published)
        .answer('b', Published);
    world.gives(Expected {
        records: links.iter().chain(&entries).collect(),
        snapshots: vec![(ROOT, 3, 300, 3), (OTHER, 4, 400, 4), (OTHER, 5, 500, 5)],
        held: vec![(What::Snapshot(ROOT, 9), Why::NoContentHere)],
    });
}

// REQ-SYNC-002
#[test]
fn the_ledger_afterwards_is_the_remote_with_the_selection() {
    let (link, entry, foreign) = (link('a', ROOT), entry(ROOT, 1), link('c', OTHER));
    let newer = newer_link('d');
    let mut world = World::new()
        .local([&link, &entry, &void('b', ROOT)])
        .newer_local(&newer_link('e'))
        .answer('a', Published);
    world.remote = with_newer(&ledger([&foreign]), [&newer]);
    let selection = world.select();
    let expected = with_newer(&ledger([&foreign, &link, &entry]), [&newer]);
    assert_eq!(after(&world.remote, &world.local, &selection), Ok(expected));
}
