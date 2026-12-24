//! What is pushed is a commit of the store, which has all of it by itself (DECISIONS D51).

use register_core::ids::CommitId;
use register_core::sync::transport::{Change, RemoteRef};
use register_host::transport::{End, TransportError};

use crate::support::git;
use crate::{Clone, Field, LEDGER, assert_same, each_git, feed, make_commit, session};

/// The ID that a name stands for in the code repository.
fn id_of(a: &Clone, name: &str) -> String {
    let id = git(&a.code, &["rev-parse", name]);
    id.trim_end().to_string()
}

/// Copies an object of the code repository into the store as it is, without what it leads to.
fn copy(a: &Clone, id: &str) {
    let kind = git(&a.code, &["cat-file", "-t", id]);
    let store = a.layout.store();
    let made = match kind.trim_end() {
        // The bytes of a tree are no text, so Git makes it once more from its listing.
        "tree" => {
            let listed = git(&a.code, &["ls-tree", id]);
            feed(&store, &["mktree", "--missing"], &listed)
        }
        kind => {
            let raw = git(&a.code, &["cat-file", kind, id]);
            feed(&store, &["hash-object", "-w", "-t", kind, "--stdin"], &raw)
        }
    };
    assert_eq!(made, id);
}

/// Checks that a commit is refused as the new value of a session, of a ledger and beside a change that is right.
fn refuse(a: &mut Clone, new: &CommitId, start: &CommitId, missing: Option<&str>) {
    let of_session = |expected| Change::write(session('7'), new.clone(), expected);
    let ledger = Change::write(RemoteRef::ledger(), new.clone(), Some(start.clone()));
    for change in [of_session(None), of_session(Some(start.clone())), ledger] {
        let expected = TransportError::NotWhole {
            name: change.name().clone(),
            commit: new.clone(),
            missing: missing.map(str::to_string),
        };
        let good = Change::write(session('6'), start.clone(), None);
        assert_eq!(a.push(&[good, change]), Err(expected));
    }
}

// REQ-PRIV-001, REQ-SYNC-006, REQ-STORE-004: Git finds in the code repository what the store lacks and sends it. The remote
// would get what is not of the register, or name what the store does not hold.
#[test]
fn what_only_the_code_repository_has_is_not_pushed() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            let mut a = field.clone("a");
            let start = a.commit(&[("start", "0\n")], &[]);
            a.publish(&start, None);
            let head = CommitId::new(&id_of(&a, "HEAD")).unwrap();
            let by_hand = format!("{LEDGER}:refs/kept/ledger");
            git(&a.code, &["fetch", "-q", "origin", &by_hand]);
            let theirs = make_commit(&a.code, &[("theirs", "1\n")], &[&start]);
            let gap = make_commit(&a.code, &[("theirs", "1\n")], &[&theirs]);
            let next = make_commit(&a.code, &[("theirs", "1\n")], &[&gap, &start]);
            let before = a.footprint();
            refuse(&mut a, &head, &start, Some(head.as_str()));
            for part in ["", "^{tree}", ":records", ":records/theirs"] {
                let id = id_of(&a, &format!("{}{part}", theirs.as_str()));
                refuse(&mut a, &theirs, &start, Some(&id));
                copy(&a, &id);
            }
            // A gap in the history. Git 2.34 gives up at a commit that is not there, without its name.
            copy(&a, next.as_str());
            let missing = program.is_empty().then_some(gap.as_str());
            refuse(&mut a, &next, &start, missing);
            for name in ["refs/register/sessions", "refs/heads/refs"] {
                assert_eq!(field.value(name), "");
            }
            assert_eq!(field.value(LEDGER), start.as_str());
            // With all of it the same push is right.
            a.publish(&theirs, Some(&start));
            assert_same(&before, &a.footprint());
        }
    });
}

// REQ-SYNC-005: what the remote has already, by the value that is expected, need not be whole here.
#[test]
fn the_expected_value_ends_the_look() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        let old = a.commit(&[("old", "1\n")], &[]);
        let kept = Change::write(session('7'), old.clone(), None);
        assert_eq!(a.push_one(kept), End::Taken);
        let raw = git(a.layout.store(), &["cat-file", "commit", old.as_str()]);
        let write = ["hash-object", "-w", "-t", "commit", "--stdin"];
        feed(&b.layout.store(), &write, &raw);
        let new = b.commit(&[("new", "1\n")], &[&old]);
        let before = b.footprint();
        // Without that value all of it is looked at, and with the wrong one too.
        let mut missing = b.push(&[Change::write(session('8'), new.clone(), None)]);
        assert!(matches!(missing, Err(TransportError::NotWhole { .. })));
        let other = b.commit(&[("other", "1\n")], &[]);
        missing = b.push(&[Change::write(session('7'), new.clone(), Some(other))]);
        assert!(matches!(missing, Err(TransportError::NotWhole { .. })));
        let change = Change::write(session('7'), new.clone(), Some(old));
        assert_eq!(b.push_one(change), End::Taken);
        assert_eq!(field.value(session('7').as_str()), new.as_str());
        assert_same(&before, &b.footprint());
    });
}

// REQ-NFR-008, REQ-SYNC-006: the ID of something else, or of the other length, of which Git takes the start.
#[test]
fn only_a_commit_is_pushed() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let store = a.layout.store();
        let tag = format!(
            "object {}\ntype commit\ntag v\ntagger a <a@x> 1 +0000\n\nm\n",
            one.as_str()
        );
        let tag = feed(&store, &["mktag"], &tag);
        let part = |part: &str| git(&store, &["rev-parse", &format!("{}{part}", one.as_str())]);
        let before = a.footprint();
        for id in [tag, part("^{tree}"), part(":records/one")] {
            let id = CommitId::new(id.trim_end()).unwrap();
            let name = session('7');
            let change = Change::write(name.clone(), id.clone(), None);
            let failed = a.push(&[change]);
            assert_eq!(failed, Err(TransportError::NotCommit { name, id }));
        }
        let long = CommitId::new(&format!("{}{}", one.as_str(), "0".repeat(24))).unwrap();
        let change = Change::write(session('7'), long.clone(), None);
        let not_here = TransportError::NotWhole {
            name: session('7'),
            commit: long.clone(),
            missing: Some(long.as_str().to_string()),
        };
        assert_eq!(a.push(&[change]), Err(not_here));
        let change = Change::write(session('7'), one, Some(long.clone()));
        let not_here = TransportError::NotInStore {
            name: session('7'),
            expected: long,
        };
        assert_eq!(a.push(&[change]), Err(not_here));
        assert_eq!(field.value("refs/register"), "");
        assert_same(&before, &a.footprint());
    });
}

// REQ-PRIV-001, REQ-SYNC-006, DECISIONS D51: Git takes the bare ID of a commit for a branch with that name when there is
// one, and would push the user's commit.
#[test]
fn a_branch_that_is_called_like_the_commit_is_not_pushed() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        for place in ["refs/heads", "refs/tags"] {
            let name = format!("{place}/{}", one.as_str());
            git(&a.code, &["update-ref", &name, "HEAD"]);
        }
        let before = a.footprint();
        for change in [
            Change::write(RemoteRef::ledger(), one.clone(), None),
            Change::write(session('7'), one.clone(), None),
        ] {
            let name = change.name().clone();
            assert_eq!(a.push_one(change), End::Taken);
            assert_eq!(field.value(name.as_str()), one.as_str());
        }
        assert_same(&before, &a.footprint());
    });
}

// REQ-SYNC-005: whoever may push can put anything at the ref of a session. The next one who has something for it replaces it.
#[test]
fn what_is_no_commit_can_be_replaced() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let kept = Change::write(session('8'), one.clone(), None);
        assert_eq!(a.push_one(kept), End::Taken);
        let name = session('7');
        let before = a.footprint();
        for part in ["^{tree}", ":records/one"] {
            let odd = format!("{}{part}", one.as_str());
            git(&field.remote, &["update-ref", name.as_str(), &odd]);
            let odd = CommitId::new(&field.value(name.as_str())).unwrap();
            let failed = a.fetch(&name, &odd, None);
            assert!(matches!(failed, Err(TransportError::NotCommit { .. })));
            let new = a.commit(&[("new", part)], &[]);
            let change = Change::write(name.clone(), new.clone(), Some(odd));
            assert_eq!(a.push_one(change), End::Taken);
            assert_eq!(field.value(name.as_str()), new.as_str());
        }
        assert_same(&before, &a.footprint());
    });
}
