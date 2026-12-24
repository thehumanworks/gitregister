//! A push writes to the ref that it names and to nothing whose name only ends like that one (DECISIONS D51).

use register_core::ids::CommitId;
use register_core::sync::transport::{Change, RemoteRef};
use register_host::transport::End;

use crate::support::git;
use crate::{Field, assert_same, each_git, session};

/// The other names for which Git takes the whole name of a ref.
fn others(name: &RemoteRef) -> [String; 5] {
    let name = name.as_str();
    [
        format!("refs/{name}"),
        format!("refs/tags/{name}"),
        format!("refs/heads/{name}"),
        format!("refs/remotes/{name}"),
        format!("refs/remotes/{name}/HEAD"),
    ]
}

// REQ-SYNC-009, REQ-STORE-004, REQ-LEDGER-005, DECISIONS D51: the ref is gone since the look, and the other name has the
// very commit that was expected. Git takes that one for the place, and with it the ref in the code repository that
// follows a branch.
#[test]
fn nothing_is_written_to_a_name_that_ends_like_the_ref() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        let kept = Change::write(session('9'), one.clone(), None);
        assert_eq!(a.push_one(kept), End::Taken);
        let before = a.footprint();
        for name in [RemoteRef::ledger(), session('7')] {
            for other in others(&name) {
                git(&field.remote, &["update-ref", &other, one.as_str()]);
                let change = Change::write(name.clone(), two.clone(), Some(one.clone()));
                let gone = Change::delete(name.clone(), one.clone());
                for change in [Some(change), gone].into_iter().flatten() {
                    let pushed = a.push(&[change]).unwrap();
                    let there = CommitId::new(&field.value(&other));
                    assert_eq!(there.as_ref(), Some(&one), "{other} was written");
                    assert_eq!(pushed.ends, [(name.clone(), End::Moved)], "{other}");
                    assert!(pushed.at[0].refs.is_empty());
                    assert_eq!(field.value(name.as_str()), "");
                    assert_same(&before, &a.footprint());
                }
                git(&field.remote, &["update-ref", "-d", &other]);
            }
        }
    });
}

// REQ-SYNC-005: what is expected of the other names of one ref is about that ref alone.
#[test]
fn a_name_that_ends_like_one_ref_stops_no_other() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        let before = a.footprint();
        a.publish(&one, None);
        let old = Change::write(session('8'), one.clone(), None);
        assert_eq!(a.push_one(old), End::Taken);
        let branch = format!("refs/heads/{}", session('7').as_str());
        git(&field.remote, &["update-ref", &branch, one.as_str()]);
        let write = |name| Change::write(name, two.clone(), Some(one.clone()));
        let changes = [RemoteRef::ledger(), session('7'), session('8')].map(write);
        let ends = a.push(&changes).unwrap().ends;
        let ends: Vec<End> = ends.into_iter().map(|(_, end)| end).collect();
        assert_eq!(ends, [End::Taken, End::Moved, End::Taken]);
        assert_eq!(field.value(&branch), one.as_str());
        assert_same(&before, &a.footprint());
    });
}
