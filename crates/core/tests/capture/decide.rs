//! The steps of the decision, one by one.

use std::slice::from_ref;

use register_core::capture::{Captured, Decision, MAX_REPLACED, Part, Source, Writing};
use register_core::ids::SnapshotId;
use register_core::record::{Body, Manifest, Provider, Record, Scope, SessionBody, SessionParts};

use crate::world::{
    PATH, SECOND, TOKEN, World, header, key, prepared, prompt, rules, sorted, source, time,
};

fn text(prompts: &[&str]) -> String {
    let prompts = prompts.iter().map(|text| prompt(text, Some(100)));
    [header("")].into_iter().chain(prompts).collect()
}

fn unchanged(decision: &Decision) -> &SnapshotId {
    match decision {
        Decision::Unchanged { snapshot, .. } => snapshot,
        other => panic!("not unchanged: {other:?}"),
    }
}

fn writing(decision: Decision) -> Writing {
    match decision {
        Decision::Write(writing) => *writing,
        other => panic!("nothing to write: {other:?}"),
    }
}

/// Parts of the same session with another transcript of `bytes` bytes.
fn parts_of(manifest: &Manifest) -> SessionParts {
    let body = manifest.body();
    SessionParts {
        session: body.session().clone(),
        parent: body.parent().cloned(),
        provider: body.provider().clone(),
        started: body.started(),
        ended: body.ended(),
        stats: body.stats().clone(),
        transcript: body.transcript().clone(),
        replaces: body.replaces().to_vec(),
        scope: body.scope(),
    }
}

// REQ-CAPTURE-005: step 1. A purge between two captures, and before the first one.
#[test]
fn a_purged_session_is_never_captured_again() {
    for is_captured_before in [true, false] {
        let mut world = World::default();
        if is_captured_before {
            world.new_snapshot(&text(&["a"]), &rules(&[]));
        }
        world.tombstone(None);
        for prompts in [&["a"][..], &["a", "b"]] {
            let decision = world.capture(source(text(prompts).as_bytes(), 1), &rules(&[]));
            assert_eq!(decision, Decision::Purged);
        }
        assert_eq!(world.loaded, 0);
    }
}

// REQ-CAPTURE-005: steps 5a and 8. Unchanged stores nothing, whatever the time of the file says by now.
#[test]
fn an_unchanged_file_stores_nothing() {
    let mut world = World::default();
    let one = text(&["a"]);
    let (first, replaced) = world.new_snapshot(&one, &rules(&[]));
    assert!(replaced.is_empty());
    let after = world.clone();
    // Only the time of the file in the state changes, and only once.
    let later = Captured {
        modified: Some(900 * SECOND),
        ..after.captured.clone().unwrap()
    };
    for (modified, captured) in [(500, None), (900, Some(later)), (900, None)] {
        let decision = world.capture(source(one.as_bytes(), modified), &rules(&[]));
        let expected = Decision::Unchanged {
            snapshot: first.clone(),
            captured,
        };
        assert_eq!(decision, expected);
    }
    assert_eq!((&world.ledger, &world.tree), (&after.ledger, &after.tree));
    assert_eq!(world.loaded, 0);

    // Also without the state, which is then made anew.
    world.captured = None;
    let decision = world.capture(source(one.as_bytes(), 500), &rules(&[]));
    assert_eq!(unchanged(&decision), &first);
    assert_eq!(world.captured, after.captured);
    // And when the state is about something else.
    world.captured.as_mut().unwrap().path = "/other".to_string();
    world.capture(source(one.as_bytes(), 500), &rules(&[]));
    assert_eq!(world.captured, after.captured);
}

// REQ-CAPTURE-005: what the state says after a capture.
#[test]
fn the_state_says_which_file_gave_which_snapshot() {
    let rules = rules(&[]);
    // A marker that is there already changes nothing, and `plain` is about the bytes and not about what was found.
    let marked = "[REDACTED:github-token]";
    for (text, plain) in [(TOKEN, false), ("a", true), (marked, true)] {
        for settled in [Some(7), None] {
            let mut world = World::default();
            let one = header("") + &prompt(text, None);
            let mut source = source(one.as_bytes(), 500);
            source.settled = settled;
            let snapshot = writing(world.capture(source, &rules));
            let expected = Captured {
                path: PATH.to_string(),
                bytes: one.len() as u64,
                modified: settled,
                rules: rules.digest().map(str::to_string),
                snapshot: snapshot.manifest.snapshot_id().clone(),
                plain,
                parts: Vec::new(),
            };
            assert_eq!(world.captured, Some(expected));
        }
    }
}

// REQ-CAPTURE-005, REQ-NFR-004: of a thread of several files the state names each one, the first one by itself.
#[test]
fn the_state_names_every_file_of_a_thread() {
    let rules = rules(&[]);
    let one = text(&["a", "b"]);
    let part = |bytes| Part {
        path: "/later".to_string(),
        bytes,
        modified: Some(9),
    };
    let mut world = World::default();
    for (size, is_new) in [(20, true), (30, false)] {
        let parts = [part(one.len() as u64 - size)];
        let source = Source {
            size,
            parts: &parts,
            ..source(one.as_bytes(), 500)
        };
        let decision = world.capture(source, &rules);
        assert_eq!(matches!(decision, Decision::Write(_)), is_new);
        let captured = world.captured.clone().unwrap();
        assert_eq!((captured.bytes, &captured.parts[..]), (size, &parts[..]));
        assert_eq!(captured.path, PATH);
        // The stored transcript is what the files are together.
        assert!(captured.plain);
    }
}

/// A session that worked in the repository, with these prompts.
fn here(prompts: &[&str]) -> String {
    let prompts = prompts.iter().map(|text| prompt(text, Some(100)));
    let header = header(",\"cwd\":\"/work/project\"");
    [header].into_iter().chain(prompts).collect()
}

fn outside(text: &str) -> Source<'_> {
    Source {
        is_outside: true,
        ..source(text.as_bytes(), 500)
    }
}

/// The scopes of the current snapshots.
fn scopes(world: &World) -> Vec<Scope> {
    let state = world.ledger.session(&key()).unwrap();
    let entries = state.current().iter().flat_map(|id| state.entries(id));
    entries.map(|entry| entry.body().scope()).collect()
}

// REQ-PRIV-004, REQ-CAPTURE-005: step 3. Of a session that was outside no snapshot with this transcript, or with the beginning
// of it, says `repo` after a capture. The other way nothing changes.
#[test]
fn a_session_that_was_outside_gets_a_new_snapshot() {
    let rules = rules(&[]);
    let one = here(&["a"]);
    for has_content in [true, false] {
        let mut world = World::default();
        let (first, _) = world.new_snapshot(&one, &rules);
        assert_eq!(scopes(&world), [Scope::Repo]);
        if !has_content {
            world.tree.clear();
        }
        let second = writing(world.capture(outside(&one), &rules));
        assert_eq!(second.manifest.body().replaces(), from_ref(&first));
        assert!(second.record.is_some() && second.kept.is_empty());
        assert_eq!(scopes(&world), [Scope::Mixed]);
        assert_eq!(world.loaded, 0);
        let after = world.clone();
        for source in [outside(&one), source(one.as_bytes(), 500)] {
            let decision = world.capture(source, &rules);
            assert_eq!(unchanged(&decision), second.manifest.snapshot_id());
        }
        assert_eq!((&world.ledger, &world.tree), (&after.ledger, &after.tree));
        assert_eq!(world.captured, after.captured);
    }
}

// REQ-PRIV-004, REQ-CAPTURE-005: beside a snapshot that says `mixed` one of another clone can say `repo`, and there can be more
// than one capture replaces.
#[test]
fn every_snapshot_that_says_repo_is_replaced() {
    let rules = rules(&[]);
    let one = here(&["a"]);
    let mut world = World::default();
    let first = writing(world.capture(outside(&one), &rules));
    let beside = 2 * MAX_REPLACED;
    for number in 0..beside {
        let mut parts = parts_of(&first.manifest);
        parts.scope = Scope::Repo;
        parts.ended = time(1000 + number as u64);
        let manifest = Manifest::new(SessionBody::new(parts).unwrap(), None).unwrap();
        let record = Record::new(Body::Session(manifest.entry().clone())).unwrap();
        assert!(world.ledger.insert(record));
    }
    assert_eq!(scopes(&world).len(), beside + 1);
    let mut captures = 0;
    while let Decision::Write(writing) = world.capture(outside(&one), &rules) {
        assert!(writing.manifest.body().replaces().len() <= MAX_REPLACED);
        captures += 1;
        assert!(captures < 5);
    }
    assert_eq!(scopes(&world), [Scope::Mixed]);
}

// REQ-PRIV-004, REQ-CAPTURE-005 (ARCHITECTURE section 5.3, step 3): the snapshot carries the scope on. What continues one that
// says `mixed` says so too, although nothing else does any more, and also when the store lacks its content.
#[test]
fn what_continues_a_mixed_snapshot_is_mixed() {
    let rules = rules(&[]);
    let (one, two, three) = (here(&["a"]), here(&["a", "b"]), here(&["a", "b", "c"]));
    for has_content in [true, false] {
        let mut world = World::default();
        let first = writing(world.capture(outside(&one), &rules)).manifest;
        assert_eq!(first.body().scope(), Scope::Mixed);
        if !has_content {
            world.tree.clear();
        }
        let mut before = first.snapshot_id().clone();
        for text in [&two, &three] {
            let source = source(text.as_bytes(), 500);
            let alone = prepared(source, &rules).unwrap();
            assert_eq!(alone.scope(), Scope::Repo);
            let next = writing(world.capture(source, &rules));
            assert_eq!(next.manifest.body().replaces(), [before]);
            assert_eq!(next.manifest.body().scope(), Scope::Mixed);
            assert_eq!(scopes(&world), [Scope::Mixed]);
            before = next.manifest.snapshot_id().clone();
        }
    }
    // A tombstone can be there before the entry, and then the capture is known by an ID that has this scope in it.
    let mut world = World::default();
    writing(world.capture(outside(&one), &rules));
    let snapshot = writing(world.clone().capture(source(two.as_bytes(), 500), &rules));
    let snapshot = snapshot.manifest.snapshot_id().clone();
    world.tombstone(Some(&snapshot));
    let decision = world.capture(source(two.as_bytes(), 500), &rules);
    assert_eq!(decision, Decision::Known { snapshot });
    // What goes on from one that says `repo` says what its places say.
    let mut world = World::default();
    world.new_snapshot(&one, &rules);
    world.new_snapshot(&two, &rules);
    assert_eq!(scopes(&world), [Scope::Repo]);
}

// REQ-PRIV-004, REQ-CAPTURE-005: one of the snapshots is enough, also one for which this capture has no room, and one that
// another transcript stands beside.
#[test]
fn one_mixed_snapshot_of_several_is_enough() {
    let rules = rules(&[]);
    let (one, two, other) = (here(&["a"]), here(&["a", "b"]), here(&["x"]));
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&one, &rules);
    let manifest = world.tree[&first].0.clone();
    let beside = |number: usize, scope| {
        let mut parts = parts_of(&manifest);
        parts.ended = time(1000 + number as u64);
        parts.scope = scope;
        Manifest::new(SessionBody::new(parts).unwrap(), None).unwrap()
    };
    // This one has no room, because those that come first are replaced.
    let mut all = (0..).map(|number| beside(number, Scope::Mixed));
    let mixed = all
        .find(|one| one.snapshot_id().as_str().starts_with("fff"))
        .unwrap();
    let others = (0..2 * MAX_REPLACED).map(|number| beside(number, Scope::Repo));
    for manifest in others.chain([mixed.clone()]) {
        let record = Record::new(Body::Session(manifest.entry().clone())).unwrap();
        assert!(world.ledger.insert(record));
    }
    let new = writing(world.clone().capture(source(two.as_bytes(), 500), &rules));
    let replaces = new.manifest.body().replaces();
    assert_eq!(replaces.len(), MAX_REPLACED);
    assert!(!replaces.contains(mixed.snapshot_id()));
    assert_eq!(new.manifest.body().scope(), Scope::Mixed);
    let new = writing(world.capture(source(other.as_bytes(), 500), &rules));
    assert_eq!(new.manifest.body().replaces(), []);
    assert_eq!(new.manifest.body().scope(), Scope::Mixed);
}

// REQ-PRIV-004, REQ-CAPTURE-005: with other rules of redaction the text is another one, and the snapshot is known by the file.
#[test]
fn the_scope_goes_on_with_other_rules() {
    let mut world = World::default();
    let one = here(&["a hidden word"]);
    let first = writing(world.capture(outside(&one), &rules(&[])));
    let next = writing(world.capture(source(one.as_bytes(), 500), &rules(&["hidden"])));
    assert_eq!(
        next.manifest.body().replaces(),
        [first.manifest.snapshot_id().clone()]
    );
    assert_eq!(scopes(&world), [Scope::Mixed]);
}

// REQ-PRIV-004, REQ-CAPTURE-005 (ARCHITECTURE section 5.3, step 3): the scope is one of the session. With other rules a capture
// stands beside the `mixed` one when something was redacted there, or when `captured/` is lost, and it is `mixed` too.
#[test]
fn a_capture_beside_a_mixed_snapshot_is_mixed() {
    let (plain, redacted) = (here(&["the zebra"]), here(&["the zebra", TOKEN]));
    for (one, is_lost) in [(&redacted, false), (&redacted, true), (&plain, true)] {
        let grown = one.clone() + &prompt("more", Some(300));
        for new in [one, &grown] {
            let mut world = World::default();
            let first = writing(world.capture(outside(one), &rules(&[])));
            let first = first.manifest.snapshot_id().clone();
            if is_lost {
                world.captured = None;
            }
            let source = source(new.as_bytes(), 500);
            let zebra = rules(&["zebra"]);
            assert_eq!(prepared(source, &zebra).unwrap().scope(), Scope::Repo);
            let next = writing(world.capture(source, &zebra)).manifest;
            assert_eq!(next.body().replaces(), []);
            assert_eq!(
                world.current(),
                sorted(vec![first, next.snapshot_id().clone()])
            );
            assert_eq!(scopes(&world), [Scope::Mixed, Scope::Mixed]);
            // It is there now, and nothing is made of it again.
            let decision = world.capture(source, &zebra);
            assert_eq!(unchanged(&decision), next.snapshot_id());
        }
    }
}

// REQ-PRIV-004, REQ-CAPTURE-005: only what is current counts. After a tombstone alone took the `mixed` snapshot away, the next
// capture says what its places say.
#[test]
fn a_removed_mixed_snapshot_says_nothing_of_the_next() {
    let rules = rules(&[]);
    let (one, two) = (here(&["a"]), here(&["a", "b"]));
    let mut world = World::default();
    let first = writing(world.capture(outside(&one), &rules)).manifest;
    world.tombstone(Some(first.snapshot_id()));
    world.tree.clear();
    writing(world.capture(source(two.as_bytes(), 500), &rules));
    assert_eq!(scopes(&world), [Scope::Repo]);
}

// REQ-CAPTURE-005, REQ-PRIV-004: a longer snapshot beside is not read when the decision does not need it: of an unchanged file,
// and of one that gets another scope, unchanged or grown.
#[test]
fn a_longer_transcript_is_read_only_when_it_decides() {
    let rules = rules(&[]);
    let (one, grown) = (here(&["a"]), here(&["a", "b"]));
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&one, &rules);
    let (beside, _) = world.new_snapshot(&here(&["x", "a much longer prompt than those"]), &rules);
    assert_eq!(world.current(), sorted(vec![first.clone(), beside]));
    world.loaded = 0;
    let decision = world.capture(source(one.as_bytes(), 500), &rules);
    assert_eq!(unchanged(&decision), &first);
    for text in [&one, &grown] {
        let mut world = world.clone();
        let new = writing(world.capture(outside(text), &rules));
        assert_eq!(new.manifest.body().replaces(), from_ref(&first));
        assert_eq!(world.loaded, 0);
    }
    assert_eq!(world.loaded, 0);
}

// REQ-CAPTURE-005: a file that got shorter, or another one, does not take the place of what is stored. That a snapshot says
// `repo` does not change it.
#[test]
fn nothing_is_lost_for_the_scope() {
    let rules = rules(&[]);
    let (long, short, other) = (here(&["a", "b"]), here(&["a"]), here(&["c"]));
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&long, &rules);
    let decision = world.capture(outside(&short), &rules);
    assert_eq!(unchanged(&decision), &first);
    assert_eq!(scopes(&world), [Scope::Repo]);
    let beside = writing(world.capture(outside(&other), &rules));
    assert_eq!(beside.manifest.body().replaces(), []);
    assert_eq!(beside.kept, [first]);
    // There is no end of new snapshots.
    let decision = world.capture(outside(&other), &rules);
    assert_eq!(unchanged(&decision), beside.manifest.snapshot_id());
}

// REQ-CAPTURE-005: step 1 comes before the scope.
#[test]
fn a_purged_session_that_was_outside_stays_purged() {
    let mut world = World::default();
    world.new_snapshot(&here(&["a"]), &rules(&[]));
    world.tombstone(None);
    let decision = world.capture(outside(&here(&["a"])), &rules(&[]));
    assert_eq!(decision, Decision::Purged);
}

// REQ-STORE-007: step 5a. The ledger has the entry and the store lacks the content: the same snapshot is written again,
// with no record, also when the transcript has no time.
#[test]
fn missing_content_is_written_again_under_the_same_id() {
    for at in [Some(100), None] {
        let one = header("") + &prompt("a", at);
        let two = one.clone() + &prompt("b", at);
        let other = header(",\"x\":1") + &prompt("c", at);
        let mut world = World::default();
        let (old, _) = world.new_snapshot(&one, &rules(&[]));
        let (beside, _) = world.new_snapshot(&other, &rules(&[]));
        let content = world.tree.remove(&old).unwrap();
        let (new, replaced) = world.new_snapshot(&two, &rules(&[]));
        assert_eq!(replaced, from_ref(&old));
        let whole = world.clone();

        // As the ref of the session was before: with the old snapshot, or without one.
        for has_old in [true, false] {
            let mut world = whole.clone();
            world.tree.remove(&new).unwrap();
            if has_old {
                world.tree.insert(old.clone(), content.clone());
            }
            world.captured = None;
            let completing = writing(world.capture(source(two.as_bytes(), 500), &rules(&[])));
            assert_eq!(completing.record, None);
            assert_eq!(completing.manifest.snapshot_id(), &new);
            assert_eq!(completing.kept, from_ref(&beside));
            assert_eq!(world.tree, whole.tree);
            assert_eq!(world.ledger, whole.ledger);
            assert_eq!(world.captured, whole.captured);
            assert_eq!(world.loaded, 0);
        }
    }
}

// REQ-STORE-007: the other half. The session has the new snapshot and the ledger lacks the entry: the same capture is
// made again, and nothing twice.
#[test]
fn a_missing_entry_is_written() {
    for at in [Some(100), None] {
        let one = header("") + &prompt("a", at);
        let two = one.clone() + &prompt("b", at);
        let mut world = World::default();
        world.new_snapshot(&one, &rules(&[]));
        let before = world.clone();
        world.new_snapshot(&two, &rules(&[]));
        let whole = world.clone();
        world.ledger = before.ledger;
        world.captured = before.captured;
        let again = writing(world.capture(source(two.as_bytes(), 500), &rules(&[])));
        assert!(again.record.is_some());
        assert_eq!((&world.ledger, &world.tree), (&whole.ledger, &whole.tree));
        assert_eq!(world.captured, whole.captured);
    }
}

// REQ-CAPTURE-005, FORMATS section 3.3: an entry that is not the projection of any manifest cannot be completed. The
// transcript is captured under its own ID and replaces the false one.
#[test]
fn a_false_entry_does_not_keep_a_transcript_out() {
    let one = text(&["a"]);
    let prepared = prepared(source(one.as_bytes(), 1), &rules(&[])).unwrap();
    let mut world = World::default();
    let right = writing(world.decide(&prepared)).manifest;
    let entry = |id: &str, parts: SessionParts| {
        let body = SessionBody::new(parts).unwrap();
        let id = SnapshotId::new(id).unwrap();
        let entry = register_core::record::SessionEntry::new(id, body).unwrap();
        Record::new(Body::Session(entry)).unwrap()
    };
    let false_id = "f".repeat(64);
    world.ledger.insert(entry(&false_id, parts_of(&right)));
    let new = writing(world.decide(&prepared));
    assert!(new.record.is_some());
    assert_eq!(
        new.manifest.body().replaces(),
        [SnapshotId::new(&false_id).unwrap()]
    );

    // With the true entry beside a false one of the same snapshot, the true one is completed.
    for provider in ["a", "b", "c", "d", "e", "f"] {
        let mut world = World::default();
        world
            .ledger
            .insert(Record::new(Body::Session(right.entry().clone())).unwrap());
        let mut parts = parts_of(&right);
        parts.provider = Provider::new("tester", Some(provider), None, None, None).unwrap();
        world
            .ledger
            .insert(entry(right.snapshot_id().as_str(), parts));
        let new = writing(world.decide(&prepared));
        assert_eq!((new.record, &new.manifest), (None, &right));
    }
}

// REQ-CAPTURE-005: step 5b. The source went back to an earlier state of itself: nothing is lost, and nothing is
// written.
#[test]
fn a_file_that_went_back_to_a_prefix_is_unchanged() {
    let mut world = World::default();
    let one = text(&["a"]);
    let (_, _) = world.new_snapshot(&one, &rules(&[]));
    let (long, _) = world.new_snapshot(&text(&["a", "b"]), &rules(&[]));
    let after = world.clone();
    let decision = world.capture(source(one.as_bytes(), 1), &rules(&[]));
    assert_eq!(
        decision,
        Decision::Unchanged {
            snapshot: long.clone(),
            captured: None
        }
    );
    assert_eq!(world.loaded, 1);
    // The state still says how the file was when it gave the snapshot.
    assert_eq!(world.captured, after.captured);

    // Another transcript that is longer does not hold it, and the one that does is found whatever their order.
    let (other, _) = world.new_snapshot(&text(&["x", "a much longer prompt"]), &rules(&[]));
    assert_eq!(world.current(), sorted(vec![long.clone(), other]));
    let decision = world.capture(source(one.as_bytes(), 1), &rules(&[]));
    assert_eq!(unchanged(&decision), &long);
    assert_eq!(world.loaded, 1 + 2);
    // The largest one is asked for first.
    let prepared = prepared(source(one.as_bytes(), 1), &rules(&[])).unwrap();
    let state = world.ledger.session(&key()).unwrap();
    let local: Vec<Manifest> = world.tree.values().map(|(one, _)| one.clone()).collect();
    let known = register_core::capture::Known {
        state: Some(&state),
        local: &local,
        captured: None,
    };
    let sizes = register_core::capture::to_compare(&prepared, &known);
    let sizes = sizes
        .iter()
        .map(|id| known.local(id).unwrap().body().transcript().bytes());
    assert!(sizes.is_sorted_by(|a, b| a > b));
}

// REQ-CAPTURE-005, REQ-NFR-004: a stored transcript is read only when the file can be the beginning of it and the
// ledger does not settle it.
#[test]
fn no_transcript_is_read_that_cannot_matter() {
    let mut world = World::default();
    let one = text(&["abc"]);
    let (first, _) = world.new_snapshot(&one, &rules(&[]));
    // As long as the first, so neither can be the beginning of the other.
    world.new_snapshot(&text(&["xyz"]), &rules(&[]));
    assert_eq!(world.loaded, 0);
    world.tree.retain(|id, _| *id == first);
    // A longer one that is not its continuation.
    let mut alone = World::default();
    alone.new_snapshot(&text(&["a longer prompt"]), &rules(&[]));
    world.ledger = world.ledger.merge(&alone.ledger).unwrap();
    world.tree.append(&mut alone.tree);
    let mut lost = world.clone();
    let decision = world.capture(source(one.as_bytes(), 1), &rules(&[]));
    assert_eq!(unchanged(&decision), &first);
    assert_eq!(world.loaded, 0);
    lost.tree.remove(&first);
    let completing = writing(lost.capture(source(one.as_bytes(), 1), &rules(&[])));
    assert_eq!(completing.record, None);
    assert_eq!(lost.loaded, 0);
}

// REQ-CAPTURE-005: step 6 by content, and what the common cases read from the store: nothing.
#[test]
fn a_file_that_grew_replaces_what_it_continues() {
    for has_state in [true, false] {
        let mut world = World::default();
        let mut last = Vec::new();
        for prompts in [&["a"][..], &["a", "b"], &["a", "b", "c"]] {
            let (new, replaced) = world.new_snapshot(&text(prompts), &rules(&[]));
            assert_eq!(replaced, last);
            assert_eq!(world.current(), from_ref(&new));
            assert_eq!(world.tree.keys().collect::<Vec<_>>(), [&new]);
            last = vec![new];
            if !has_state {
                world.captured = None;
            }
        }
        assert_eq!(world.loaded, 0);
    }
}

// REQ-CAPTURE-005: the content of what is replaced need not be here; the entry says enough.
#[test]
fn a_snapshot_without_content_is_continued_too() {
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&text(&["a"]), &rules(&[]));
    world.tree.clear();
    let (_, replaced) = world.new_snapshot(&text(&["a", "b"]), &rules(&[]));
    assert_eq!(replaced, [first]);
}

// REQ-CAPTURE-005: a rewritten file continues nothing, so both captures stay.
#[test]
fn a_rewritten_file_stands_beside_the_earlier_capture() {
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&text(&["a", "b"]), &rules(&[]));
    let (second, replaced) = world.new_snapshot(&text(&["x", "b", "c"]), &rules(&[]));
    assert!(replaced.is_empty());
    assert_eq!(world.current(), sorted(vec![first.clone(), second.clone()]));
    assert_eq!(world.tree.len(), 2);
    // It goes on from the second, and the first stays.
    let (third, replaced) = world.new_snapshot(&text(&["x", "b", "c", "d"]), &rules(&[]));
    assert_eq!(replaced, [second]);
    assert_eq!(world.current(), sorted(vec![first, third]));
}

// REQ-CAPTURE-005, REQ-REDACT-003: step 6 by local knowledge. Other rules give other bytes, so only the state can tell
// that the new capture continues the old one.
#[test]
fn other_rules_replace_only_with_the_state() {
    let one = text(&["the zebra"]);
    let grown = text(&["the zebra", "more"]);
    for new in [&one, &grown] {
        let mut world = World::default();
        let (first, _) = world.new_snapshot(&one, &rules(&[]));
        let mut forgetful = world.clone();
        let (second, replaced) = world.new_snapshot(new, &rules(&["zebra"]));
        assert_eq!(replaced, from_ref(&first));
        assert_eq!(world.current(), [second]);

        forgetful.captured = None;
        let (second, replaced) = forgetful.new_snapshot(new, &rules(&["zebra"]));
        assert!(replaced.is_empty());
        assert_eq!(forgetful.current(), sorted(vec![first, second]));
    }
}

// REQ-CAPTURE-005, REQ-REDACT-003: when something was redacted, no state says that the source went on, because that
// would take a digest of what was redacted. Both captures stay, and the session is shown as diverged.
#[test]
fn other_rules_leave_a_redacted_capture_beside_the_new_one() {
    let one = text(&["the zebra", TOKEN]);
    let grown = text(&["the zebra", TOKEN, "more"]);
    for new in [&one, &grown] {
        let mut world = World::default();
        let (first, _) = world.new_snapshot(&one, &rules(&[]));
        let (second, replaced) = world.new_snapshot(new, &rules(&["zebra"]));
        assert!(replaced.is_empty());
        assert_eq!(world.current(), sorted(vec![first, second.clone()]));
        assert_eq!(world.tree.len(), 2);
        // From then on it grows as any other.
        let more = grown.clone() + &prompt("end", None);
        let (_, replaced) = world.new_snapshot(&more, &rules(&["zebra"]));
        assert_eq!(replaced, [second]);
    }
}

// REQ-CAPTURE-005: each condition of the rule about local knowledge.
#[test]
fn the_state_counts_only_for_the_same_file_that_goes_on() {
    let rules_after = rules(&["zebra"]);
    let one = text(&["the zebra"]);
    let mut before = World::default();
    let (first, _) = before.new_snapshot(&one, &rules(&[]));
    let replaced = |change: &dyn Fn(&mut World), new: &str| {
        let mut world = before.clone();
        change(&mut world);
        world.new_snapshot(new, &rules_after).1
    };
    assert_eq!(replaced(&|_| {}, &one), from_ref(&first));
    let of_another_file = |world: &mut World| {
        world.captured.as_mut().unwrap().path = "/other".to_string();
    };
    assert!(replaced(&of_another_file, &one).is_empty());
    let redacted = |world: &mut World| world.captured.as_mut().unwrap().plain = false;
    assert!(replaced(&redacted, &one).is_empty());
    // The digest is that of the snapshot, and nothing else in the state matters.
    let older = |world: &mut World| {
        let state = world.captured.as_mut().unwrap();
        (state.bytes, state.modified, state.rules) = (1, None, None);
    };
    assert_eq!(replaced(&older, &one), from_ref(&first));
    // The entry says the same as the manifest, which need not be here.
    assert_eq!(
        replaced(&|world| world.tree.clear(), &one),
        from_ref(&first)
    );
    assert!(replaced(&|_| {}, &text(&["a zebra"])).is_empty());
    assert!(replaced(&|_| {}, &text(&["zebra"])).is_empty());
    // The snapshot is not current any more.
    let scrubbed = |world: &mut World| world.tombstone(Some(&first));
    assert!(replaced(&scrubbed, &one).is_empty());
}

// REQ-CAPTURE-005: at most 16, those with the smallest IDs. The next capture takes the rest.
#[test]
fn a_capture_replaces_at_most_sixteen() {
    for extra in [0, 1, 3] {
        let long: Vec<String> = (0..20).map(|number| format!("prompt {number}")).collect();
        let long: Vec<&str> = long.iter().map(String::as_str).collect();
        // Each is a beginning of the last, and none of them knows of the others.
        let mut world = World::default();
        for end in 0..MAX_REPLACED + extra {
            let mut alone = World::default();
            alone.new_snapshot(&text(&long[..end]), &rules(&[]));
            world.ledger = world.ledger.merge(&alone.ledger).unwrap();
            world.tree.append(&mut alone.tree);
        }
        let before = world.current();
        assert_eq!(before.len(), MAX_REPLACED + extra);
        let (new, replaced) = world.new_snapshot(&text(&long), &rules(&[]));
        assert_eq!(replaced, before[..MAX_REPLACED]);
        let left = before[MAX_REPLACED..].iter().cloned().chain([new.clone()]);
        assert_eq!(world.current(), sorted(left.collect()));
        assert_eq!(world.tree.len(), extra + 1);
        let more = text(&[&long[..], &["end"]].concat());
        let (last, replaced) = world.new_snapshot(&more, &rules(&[]));
        assert_eq!(replaced.len(), extra + 1);
        assert_eq!(world.current(), [last]);
    }
}

// REQ-CAPTURE-005: step 7. The same capture was made before and was replaced, and the longer one is not here to compare
// with; or it was scrubbed, and must not come back.
#[test]
fn a_snapshot_id_is_never_used_twice() {
    let one = text(&["a"]);
    let mut world = World::default();
    let (first, _) = world.new_snapshot(&one, &rules(&[]));
    let mut scrubbed = world.clone();
    world.new_snapshot(&text(&["a", "b"]), &rules(&[]));
    world.tree.clear();
    let after = world.captured.clone();
    let known = Decision::Known {
        snapshot: first.clone(),
    };
    assert_eq!(world.capture(source(one.as_bytes(), 1), &rules(&[])), known);
    assert_eq!(world.captured, after);

    scrubbed.tombstone(Some(&first));
    let again = source(one.as_bytes(), 1);
    assert_eq!(scrubbed.capture(again, &rules(&[])), known);
    // The tombstone can come without the entry.
    let mut world = World::default();
    world.tombstone(Some(&first));
    assert_eq!(world.capture(again, &rules(&[])), known);
    // Another scrubbed snapshot is not in the way.
    let mut world = World::default();
    world.tombstone(Some(&SnapshotId::new(&"0".repeat(64)).unwrap()));
    world.new_snapshot(&one, &rules(&[]));
}

// REQ-CAPTURE-005: of several entries of one snapshot nobody can say which is right, so it is replaced only when all of
// them are continued.
#[test]
fn a_snapshot_in_conflict_is_replaced_only_when_every_entry_agrees() {
    let mut world = World::default();
    let one = text(&["a"]);
    let (first, _) = world.new_snapshot(&one, &rules(&[]));
    let state = world.captured.clone();
    let manifest = world.tree[&first].0.clone();
    let other = |change: &dyn Fn(&mut SessionParts)| {
        let mut parts = parts_of(&manifest);
        change(&mut parts);
        let body = SessionBody::new(parts).unwrap();
        let entry = register_core::record::SessionEntry::new(first.clone(), body).unwrap();
        Record::new(Body::Session(entry)).unwrap()
    };
    let same_content = other(&|parts| parts.ended = time(4000));
    let other_content = other(&|parts| {
        let digest = "0".repeat(64);
        parts.transcript =
            register_core::record::TranscriptInfo::new(5, "test-jsonl", &digest).unwrap();
    });
    for (false_entry, is_local, is_replaced) in [
        (&same_content, false, true),
        (&other_content, false, false),
        // The manifest is here and says which entry is right.
        (&other_content, true, true),
    ] {
        let mut world = world.clone();
        world.captured = None;
        world.ledger.insert(false_entry.clone());
        if !is_local {
            world.tree.clear();
        }
        // By content, and by local knowledge when the rules changed.
        let mut knowing = world.clone();
        knowing.captured = state.clone();
        let (_, replaced) = world.new_snapshot(&text(&["a", "b"]), &rules(&[]));
        assert_eq!(!replaced.is_empty(), is_replaced);
        let (_, replaced) = knowing.new_snapshot(&text(&["a", "prompt"]), &rules(&["prompt"]));
        assert_eq!(!replaced.is_empty(), is_replaced);
    }
}
