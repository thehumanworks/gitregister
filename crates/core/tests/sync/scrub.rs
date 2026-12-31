//! REQ-PRIV-003, REQ-LEDGER-001, REQ-SYNC-002. The removed set, the file and the records that may leave.
use crate::support::check;
use crate::world::*;
use register_core::record::Body;
use register_core::sync::purge::{Kind, Purging};
use register_core::sync::scrub::{self, Item};
use register_core::sync::{Input, Level};

#[test]
fn tombstones_cover_the_replaced_history_if_and_only_if_there_was_a_change() {
    check(
        100,
        16,
        |rng, size| (size, rng.below(size)),
        |&(size, earlier)| {
            let mut chain = vec![entry(ROOT, 0)];
            for number in 1..=size {
                chain.push(Entry::new(ROOT, number).replacing(number - 1).record());
            }
            chain.push(scrub(ROOT, earlier));
            chain.push(entry(OTHER, 0));
            let here = ledger(&chain);
            let session = key(ROOT);
            let state = here.session(&session).unwrap();
            let at = time(900);
            let old = snapshot(size);
            assert!(
                scrub::records(&here, &state, &[Item::missing(&old, true)], at)
                    .unwrap()
                    .is_empty()
            );
            let records = scrub::records(&here, &state, &[Item::missing(&old, false)], at).unwrap();
            let gone = ledger(&records);
            let removed = gone.session(&session).unwrap();
            assert!(scrub::written(&session, at, &gone));
            assert!(!scrub::written(&session, time(901), &gone));
            assert_eq!(scrub::latest(&session, &gone), Some(at));
            records.len() == size
                && (0..=size).all(|i| removed.scrubbed().contains(&snapshot(i)) == (i != earlier))
        },
    );
}

#[test]
fn a_scrub_does_not_publish_a_waiting_link_or_unrelated_content() {
    let session = key(ROOT);
    let old = entry(ROOT, 1);
    let removed = scrub(ROOT, 1);
    let clean = Entry::new(ROOT, 2).replacing(1).record();
    let records = [
        clean,
        removed,
        link('a', ROOT),
        entry(OTHER, 3),
        link('a', OTHER),
    ];
    for level in [Level::None, Level::Ledger, Level::All] {
        let world = World::new()
            .both([&old])
            .local(&records)
            .here(ROOT, &[2])
            .here(OTHER, &[3])
            .level(level);
        let selected = scrub::selection(
            &session,
            &Input {
                local: &world.local,
                remote: &world.remote,
                level,
                states: &world.states,
                commits: &world.commits,
                here: &world.here,
                there: &world.there,
            },
        );
        let mut tombstones = 0;
        for path in selected.records {
            match world
                .local
                .get(path.as_str())
                .unwrap()
                .known()
                .unwrap()
                .body()
            {
                Body::Session(entry) => assert_eq!(entry.snapshot(), &snapshot(2)),
                Body::Tombstone(t) => {
                    assert_eq!(t.snapshot(), Some(&snapshot(1)));
                    tombstones += 1;
                }
                other => panic!("a scrub sent {other:?}"),
            }
        }
        assert_eq!(tombstones, 1);
        for one in selected.snapshots {
            assert_eq!(one.snapshot, snapshot(2));
            assert_eq!(level, Level::All);
        }
    }
}

#[test]
fn a_purge_takes_a_scrub_over_and_never_the_other_way() {
    let session = key(ROOT);
    let held = ids(&[1]);
    let scrub = Purging::scrub(&session, time(1), vec![], None, held.clone()).unwrap();
    assert_eq!(scrub.held(), &held);
    let purge = Purging::purge(&session, time(2), vec![], Some(scrub));
    assert_eq!(purge.kind(), Kind::Purge);
    assert!(purge.held().is_empty());
    assert!(Purging::scrub(&session, time(3), vec![], Some(purge), held).is_none());
}
