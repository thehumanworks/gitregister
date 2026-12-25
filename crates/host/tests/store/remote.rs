//! The ref that keeps the ledger of a remote (ARCHITECTURE section 5.5, step 4).

use register_core::event::RemoteName;
use register_core::plan::{Moves, StorePlan, Word};
use register_host::{Applied, Damage, StoreError};

use crate::make::{adding, at, link};
use crate::plant::{self, file, ledger_format, record_path};
use crate::{FORMATS, Fixture, moves};

const NAME: &str = "refs/register/remotes/origin/ledger";

fn origin() -> RemoteName {
    RemoteName::new("origin").unwrap()
}

/// The files of a ledger with one link.
fn files(number: u64) -> Vec<plant::File> {
    let record = link(number, 1, 0);
    let path = record_path(
        "links",
        crate::make::commit(number).as_str(),
        record.encode(),
    );
    vec![ledger_format(), file(path, record.encode())]
}

// REQ-SYNC-006: what came from a remote is merged, and is kept beside the ledger of this clone.
#[test]
fn the_ledger_of_a_remote_is_kept_and_forgotten() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        assert_eq!(fixture.store().remote_ledger(&origin()), Ok(None));
        let own = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
        let theirs = plant::commit(&store, &files(2));
        let ledger = fixture.store().read_ledger(&theirs).unwrap();

        let mut plan = StorePlan::merge(own.ledger.clone(), at(100), theirs.clone(), &ledger);
        plan.keep_remote_ledger(&origin(), None, Some(theirs.clone()))
            .unwrap();
        let moved = moves(fixture.apply(&plan));
        assert!(moved.remote);
        assert_eq!(fixture.head(), moved.ledger);
        assert_eq!(
            fixture.store().remote_ledger(&origin()),
            Ok(Some(theirs.clone()))
        );
        let other = RemoteName::new("origi").unwrap();
        assert_eq!(fixture.store().remote_ledger(&other), Ok(None));
        let head = moved.ledger.unwrap();
        assert_eq!(fixture.store().read_ledger(&head).unwrap().len(), 2);
        // All of it is there.
        let again = StorePlan::merge(Some(head.clone()), at(200), theirs.clone(), &ledger);
        let mut again = again;
        again
            .keep_remote_ledger(&origin(), None, Some(theirs.clone()))
            .unwrap();
        assert_eq!(moves(fixture.apply(&again)), Moves::default());

        // A plan that was made from another commit of the remote does nothing.
        let next = plant::commit(&store, &files(3));
        let mut late = StorePlan::records(Some(head.clone()), at(300), Word::Records, []);
        late.keep_remote_ledger(&origin(), Some(head.clone()), Some(next))
            .unwrap();
        assert_eq!(fixture.apply(&late), Ok(Applied::Moved));

        let mut plan = StorePlan::records(Some(head.clone()), at(300), Word::Records, []);
        plan.keep_remote_ledger(&origin(), Some(theirs), None)
            .unwrap();
        assert!(moves(fixture.apply(&plan)).remote);
        assert_eq!(fixture.store().remote_ledger(&origin()), Ok(None));
        assert_eq!(fixture.head(), Some(head));
    }
}

// REQ-NFR-006: a ref that holds no commit is not taken for none, and one whose commit is gone still says which it was.
#[test]
fn a_damaged_ref_of_a_remote_is_told() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let own = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    plant::point(&store, NAME, own.ledger.unwrap().as_str());
    let gone = "a".repeat(40);
    std::fs::write(format!("{store}/{NAME}"), format!("{gone}\n")).unwrap();
    let found = fixture.store().remote_ledger(&origin()).unwrap().unwrap();
    assert_eq!(found.as_str(), gone);
    assert_eq!(fixture.store().has_commit(&found), Ok(false));
    std::fs::write(format!("{store}/{NAME}"), "x\n").unwrap();
    let refused = fixture.store().remote_ledger(&origin());
    let damage = Damage::Unreadable;
    assert!(
        matches!(refused, Err(StoreError::Damaged { damage: found, .. }) if found == damage),
        "{refused:?}"
    );
}
