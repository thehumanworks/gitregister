//! A replacement is a current snapshot. The next capture must inherit its scope (section 5.3).

use register_core::capture::{Decision, Settings, Source};
use register_core::record::Scope;
use register_core::sync::scrub;

use super::world::*;

// REQ-PRIV-003, REQ-PRIV-004. The only evidence for mixed scope is the earlier capture.
// A source file that still continues the transcript is used only up to that snapshot.
#[test]
fn a_scrub_keeps_mixed_scope_for_the_next_capture() {
    for has_source in [true, false] {
        let mut world = World::default();
        let first =
            header(",\"cwd\":\"/work/project\"") + &prompt("keep this latersecret", Some(100));
        let more = first.clone() + &prompt("not captured yet", Some(200));
        let input = Source {
            is_outside: true,
            ..source(first.as_bytes(), 500)
        };
        let Decision::Write(old) = world.capture(input, &rules(&[])) else {
            panic!("no capture");
        };
        assert_eq!(old.manifest.body().scope(), Scope::Mixed);
        let old = old.manifest;
        let now = rules(&["latersecret"]);
        let settings = Settings {
            rules: &now,
            limits: LIMITS,
            worktrees: &["/work/project".to_string()],
        };
        let stored = &world.tree[old.snapshot_id()].1;
        let file = has_source.then_some((PATH, more.as_bytes()));
        let change = scrub::redact(old.entry(), stored, file, &settings, read).unwrap();
        let state = world.ledger.session(&key()).unwrap();
        let records = scrub::records(
            &world.ledger,
            &state,
            std::slice::from_ref(&change),
            time(600),
        )
        .unwrap();
        assert_eq!(records.len(), 2);
        for record in records {
            assert!(world.ledger.insert(record));
        }
        let new = change.replacement().unwrap();
        let body = new.manifest.body();
        assert_eq!(body.scope(), Scope::Mixed);
        assert_eq!(body.replaces(), std::slice::from_ref(old.snapshot_id()));
        let text = std::str::from_utf8(new.transcript.as_bytes()).unwrap();
        assert!(
            !text.contains("latersecret") && !text.contains("not captured yet"),
            "{text}"
        );
        assert_eq!(
            change.from,
            Some(if has_source {
                "source file"
            } else {
                "stored transcript"
            })
        );
        world.tree.clear();
        let id = new.manifest.snapshot_id().clone();
        world
            .tree
            .insert(id.clone(), (new.manifest.clone(), text.as_bytes().to_vec()));
        let next = source(more.as_bytes(), 700);
        assert_eq!(prepared(next, &now).unwrap().scope(), Scope::Repo);
        let Decision::Write(next) = world.capture(next, &now) else {
            panic!("no second capture")
        };
        assert_eq!(next.manifest.body().scope(), Scope::Mixed);
        assert_eq!(next.manifest.body().replaces(), [id]);
        world.tombstone(None);
        assert!(matches!(
            world.capture(source(more.as_bytes(), 800), &now),
            Decision::Purged
        ));
    }
}
