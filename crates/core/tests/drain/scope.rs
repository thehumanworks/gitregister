//! The scope of what a drain captures. `core::capture` decides it, and the drain brings it to the store as it is.

use register_core::capture::Neutral;
use register_core::event::{Body, Phase};
use register_core::record::Scope;

use crate::events::{HERE, ONE, commit, commit_id, key, session};
use crate::format::{edit, edit_at, header, left_out};
use crate::world::World;

/// The scope of the session with these lines after a drain, once when it stopped and once when only a commit asked for
/// it. The ledger and the snapshot have to say the same.
fn assert_scope(symlinks: &[(&str, &str)], lines: &[String], expected: Scope) {
    assert_scope_beside(&Neutral::default(), symlinks, lines, expected);
}

/// The same with directories that say nothing.
fn assert_scope_beside(
    neutral: &Neutral,
    symlinks: &[(&str, &str)],
    lines: &[String],
    expected: Scope,
) {
    let id = commit_id('a', 1);
    for phase in [Phase::Stop, Phase::Start] {
        let mut world = World::new(200);
        let links = symlinks.iter();
        let links = links.map(|(link, real)| (link.to_string(), real.to_string()));
        world.symlinks = links.collect();
        world.neutral = neutral.clone();
        world.write(
            ONE,
            &(header(ONE, None) + &edit(90, "src/a.rs") + &lines.concat()),
        );
        world.add(1, Body::Session(session(150, ONE, phase)));
        if phase == Phase::Start {
            world.made(&id, 101, &["src/a.rs"]);
            world.add(5, Body::Commit(commit(101, &id, &[])));
        }
        world.drain();
        let snapshots: Vec<_> = world.trees[&key(ONE)].values().collect();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(
            snapshots[0].0.body().scope(),
            expected,
            "{phase:?} {lines:?}"
        );
        assert_eq!(world.scopes(), [expected], "{phase:?} {lines:?}");
    }
}

// REQ-CAPTURE-005: a session that changed a file outside the worktrees is `mixed`, although it worked in one of them.
#[test]
fn a_file_that_was_changed_elsewhere_makes_a_session_mixed() {
    assert_scope(&[], &[edit(95, "b.rs")], Scope::Repo);
    assert_scope(&[], &[edit_at(95, "/other/b.rs")], Scope::Mixed);
}

// REQ-CAPTURE-005: so is one whose reader left edits out, because nobody knows where they are.
#[test]
fn edits_that_were_left_out_make_a_session_mixed() {
    assert_scope(&[], &[left_out()], Scope::Mixed);
}

// REQ-CAPTURE-005: where a file really is counts, and not the name that the transcript has for it.
#[test]
fn the_scope_follows_the_resolved_names() {
    let out = format!("{HERE}/out");
    assert_scope(
        &[("/link", HERE)],
        &[edit_at(95, "/link/b.rs")],
        Scope::Repo,
    );
    assert_scope(&[(&out, "/other")], &[edit(95, "out/b.rs")], Scope::Mixed);
    // The worktree itself can have two names.
    assert_scope(
        &[(HERE, "/real")],
        &[edit_at(95, "/real/b.rs")],
        Scope::Repo,
    );
}

// REQ-PRIV-004, DECISIONS D37: what the agent writes for itself, and a temporary file, are no work elsewhere.
#[test]
fn a_neutral_place_leaves_the_scope_as_it_is() {
    let texts = |text: &str| vec![text.to_string()];
    let neutral = Neutral::new(
        &texts("/me/.agent"),
        &texts("/me"),
        &[texts("/tmp")],
        &texts(HERE),
    );
    let (plan, note) = (
        edit_at(95, "/me/.agent/plans/p.md"),
        edit_at(96, "/tmp/note"),
    );
    let lines = [plan, note, edit_at(97, "/other/b.rs")];
    assert_scope_beside(&neutral, &[], &lines[..2], Scope::Repo);
    assert_scope_beside(&neutral, &[], &lines, Scope::Mixed);
    assert_scope(&[], &lines[..2], Scope::Mixed);
}
