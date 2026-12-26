//! The refs that keep the ledger and the sessions of a remote, and the commits that are made for one (ARCHITECTURE section
//! 5.5, steps 4, 6 and 7).

use std::collections::BTreeMap;

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::plan::{Draft, Moves, StorePlan, Word};
use register_host::{Applied, Damage, Drafted, Host, Locked, OfRemote, StoreError};

use crate::make::{adding, at, link, redacted, session, snapshot};
use crate::plant::{self, file, ledger_format, record_path};
use crate::{FORMATS, Fixture, hold, moves};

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

fn session_name(remote: &str, number: u64) -> String {
    let id = session(number).id().as_str().to_string();
    format!("refs/register/remotes/{remote}/sessions/{}/{id}", &id[..2])
}

// REQ-SYNC-006, ARCHITECTURE section 5.5: what the store knows of the sessions of remotes is their refs and nothing beside.
#[test]
fn the_sessions_of_remotes_are_kept_by_name() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        assert_eq!(fixture.store().remotes(), Ok(BTreeMap::new()));
        let head = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)]))).ledger;
        let theirs = plant::commit(&store, &files(2));
        let mut plan = StorePlan::records(head.clone(), at(1), Word::Records, []);
        plan.keep_remote_ledger(&origin(), None, Some(theirs.clone()))
            .unwrap();
        let ids = [1, 2].map(|number| session(number).id().clone());
        for id in &ids {
            plan.keep_remote_session(&origin(), id, None, Some(theirs.clone()))
                .unwrap();
        }
        assert_eq!(moves(fixture.apply(&plan)).remote_sessions, 2);
        // A name that no version makes is passed over.
        let strange = "refs/register/remotes/origin/sessions/zz/x";
        plant::point(&store, strange, theirs.as_str());
        let expected = OfRemote {
            ledger: Some(theirs.clone()),
            sessions: ids.iter().map(|id| (id.clone(), theirs.clone())).collect(),
        };
        let found = fixture.store().remotes().unwrap();
        assert_eq!(found, BTreeMap::from([("origin".to_string(), expected)]));

        let late = |old: &CommitId| {
            let mut plan = StorePlan::records(head.clone(), at(2), Word::Records, []);
            plan.keep_remote_session(&origin(), &ids[0], Some(old.clone()), None)
                .unwrap();
            plan
        };
        let wrong = head.clone().unwrap();
        assert_eq!(fixture.apply(&late(&wrong)), Ok(Applied::Moved));
        assert_eq!(moves(fixture.apply(&late(&theirs))).remote_sessions, 1);
        assert_eq!(moves(fixture.apply(&late(&theirs))), Moves::default());
        let refs = fixture.refs();
        assert!(!refs.contains(&session_name("origin", 1)), "{refs}");
        assert!(refs.contains(&session_name("origin", 2)), "{refs}");
    }
}

// REQ-SYNC-003, REQ-LEDGER-001: a commit for a remote is made in the store and no ref names it, not a temporary one either.
#[test]
fn a_draft_moves_no_ref() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let head = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)]))).ledger;
        let theirs = plant::commit(&store, &files(2));
        let before = fixture.refs();
        let lock = hold(&mut fixture.host, &fixture.layout.clone());
        let draft = Draft::ledger(Some(theirs.clone()), at(5), [link(3, 1, 0)]);
        let made = fixture.store().draft(&draft, lock).unwrap();
        let ledger = made.ledger.unwrap();
        assert_eq!(fixture.store().read_ledger(&ledger).unwrap().len(), 2);
        let text = fixture.git(&["cat-file", "commit", ledger.as_str()]);
        assert!(
            text.contains(&format!("\nparent {}\n", theirs.as_str())),
            "{text}"
        );
        assert!(text.ends_with("\n\npublish\n"), "{text}");
        // The first one of a remote is whole too.
        let first = Draft::ledger(None, at(5), [link(3, 1, 0)]);
        let first = fixture.store().draft(&first, lock).unwrap().ledger.unwrap();
        assert_eq!(fixture.store().read_ledger(&first).unwrap().len(), 1);

        let transcript = redacted("text\n");
        let mut draft = Draft::sessions(at(5));
        let of = session(4);
        draft
            .add_session(&of, vec![snapshot(&of, 1, &transcript)])
            .unwrap();
        let made = fixture.store().draft(&draft, lock).unwrap();
        assert_eq!(made.ledger, None);
        let sessions: Vec<_> = made.sessions.into_iter().collect();
        let read = fixture.store().read_sessions(&sessions).unwrap();
        assert_eq!(read[0].as_ref().unwrap().snapshots().len(), 1);

        assert_eq!(fixture.refs(), before);
        let nothing = Draft::sessions(at(5));
        assert_eq!(
            fixture.store().draft(&nothing, lock),
            Ok(Drafted::default())
        );
        // A record that the parent has already is no addition.
        let twice = Draft::ledger(Some(theirs), at(5), [link(2, 1, 0)]);
        let refused = fixture.store().draft(&twice, lock);
        assert!(matches!(refused, Err(StoreError::NotAnAddition { .. })));
        assert_eq!(fixture.refs(), before);
        fixture.host.unlock(&fixture.layout.lock()).unwrap();
        let busy = fixture.store().draft(&nothing, Locked::Busy);
        assert_eq!(busy, Err(StoreError::Busy));
        assert_eq!(fixture.head(), head);
    }
}
