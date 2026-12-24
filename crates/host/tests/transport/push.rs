//! What a push does, and how a change that was not taken ends: acceptance (d) and (g).

use register_core::sync::transport::{Answer, Ask, Change, RemoteRef, Taken};
use register_host::transport::{End, NoAnswer, TransportError};

use crate::support::git;
use crate::{Field, LEDGER, assert_same, each_git, session, value};

// REQ-SYNC-005, REQ-SYNC-009, REQ-STORE-004, REQ-STORE-003
#[test]
fn a_push_creates_forwards_replaces_and_deletes() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            // These are about branches, and do not stop a change that names what it expects.
            for key in ["receive.denyNonFastForwards", "receive.denyDeletes"] {
                git(&field.remote, &["config", key, "true"]);
            }
            let mut a = field.clone("a");
            let before = a.footprint();
            let one = a.commit(&[("one", "1\n")], &[]);
            let two = a.commit(&[("two", "2\n")], &[&one]);
            let (x, y) = (
                a.commit(&[("x", "x\n")], &[]),
                a.commit(&[("y", "y\n")], &[]),
            );
            let (ledger, name) = (RemoteRef::ledger(), session('7'));
            let steps = [
                (
                    Change::write(ledger.clone(), one.clone(), None),
                    Taken::Created,
                ),
                (
                    Change::write(ledger.clone(), two.clone(), Some(one.clone())),
                    Taken::Forwarded,
                ),
                (
                    Change::write(ledger.clone(), two.clone(), Some(two.clone())),
                    Taken::AlreadyThere,
                ),
                (Change::write(name.clone(), x.clone(), None), Taken::Created),
                (
                    Change::write(name.clone(), y.clone(), Some(x.clone())),
                    Taken::Replaced,
                ),
                (
                    Change::delete(name.clone(), y.clone()).unwrap(),
                    Taken::Deleted,
                ),
            ];
            for (change, taken) in steps {
                let pushed = a.push(std::slice::from_ref(&change)).unwrap();
                assert_eq!(pushed.ends, [(change.name().clone(), End::Taken)]);
                assert_eq!(pushed.no_answer, None);
                assert_eq!(pushed.at.len(), 1);
                assert_eq!(pushed.at[0].url, field.url());
                assert_eq!(pushed.at[0].refs[change.name()], Answer::Taken(taken));
                let new = change.new_value().map_or("", |id| id.as_str());
                assert_eq!(field.value(change.name().as_str()), new);
            }
            // The remote has all of it by itself.
            git(&field.remote, &["fsck", "--full", "--strict"]);
            assert_same(&before, &a.footprint());
        }
    });
}

// REQ-STORE-004, REQ-NFR-009, REQ-PRIV-001: an old Git fetches what a partial clone lacks although it is asked not to. What
// it fetches goes to the store: here the old value of a session, which only the remote has.
#[test]
fn a_push_from_a_clone_that_lacks_something_changes_nothing_in_it() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", crate::PROJECT)], &[]);
        a.publish(&first, None);
        let theirs = a.commit(&[("theirs", "1\n")], &[]);
        for (name, options) in [
            ("shallow", &["--depth=1"][..]),
            ("blobless", &["--filter=blob:none"]),
            ("treeless", &["--filter=tree:0"]),
        ] {
            let mut b = field.clone_with(name, options);
            let before = b.footprint();
            let old = field.value(session('7').as_str());
            let old = register_core::ids::CommitId::new(&old);
            let change = Change::write(session('7'), theirs.clone(), old);
            assert_eq!(a.push_one(change), End::Taken);
            let mine = b.commit(&[("mine", name)], &[]);
            let change = Change::write(session('7'), mine.clone(), Some(theirs.clone()));
            let not_here = TransportError::NotInStore {
                name: session('7'),
                expected: theirs.clone(),
            };
            assert_eq!(b.push(std::slice::from_ref(&change)), Err(not_here));
            assert_eq!(field.value(session('7').as_str()), theirs.as_str());
            // The commit without its files. It should not be, and an old Git fetches the rest when the new commit continues it.
            let raw = git(&field.remote, &["cat-file", "commit", theirs.as_str()]);
            let command = ["hash-object", "-w", "-t", "commit", "--stdin"];
            let made = crate::feed(&b.layout.store(), &command, &raw);
            assert_eq!(made, theirs.as_str());
            let mine = b.commit(&[("mine", name)], &[&theirs]);
            let change = Change::write(session('7'), mine.clone(), Some(theirs.clone()));
            assert_eq!(b.push_one(change), End::Taken);
            let gone = Change::delete(session('7'), mine.clone()).unwrap();
            assert_eq!(b.push_one(gone), End::Taken);
            let expected = b.fetch_ledger(None);
            let next = b.commit(&[("next", name)], &[&expected]);
            b.publish(&next, Some(&expected));
            assert_same(&before, &b.footprint());
        }
    });
}

// REQ-SYNC-005: many refs in one push, each with a result of its own.
#[test]
fn each_change_of_a_push_ends_by_itself() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[]);
        field.remote_hook(
            "update",
            "case $1 in */sessions/88/*) echo no >&2; exit 1;; esac",
        );
        assert_eq!(
            a.push_one(Change::write(session('7'), one.clone(), None)),
            End::Taken
        );
        let changes = [
            Change::write(session('9'), two.clone(), None),
            Change::write(session('8'), two.clone(), None),
            // It is there already, with another value.
            Change::write(session('7'), two.clone(), None),
            Change::write(session('6'), two.clone(), Some(one.clone())),
        ];
        let pushed = a.push(&changes).unwrap();
        let ends: Vec<End> = pushed.ends.iter().map(|(_, end)| *end).collect();
        assert_eq!(ends, [End::Taken, End::Refused, End::Moved, End::Moved]);
        let names: Vec<&RemoteRef> = pushed.ends.iter().map(|(name, _)| name).collect();
        assert_eq!(names, changes.iter().map(Change::name).collect::<Vec<_>>());
        assert_eq!(field.value(session('9').as_str()), two.as_str());
        assert_eq!(field.value(session('7').as_str()), one.as_str());
        assert!(pushed.words.contains("no"), "what the hook said is kept");
        let nothing = a.push(&[]).unwrap();
        assert_eq!(
            (nothing.ends.len(), nothing.at.len(), nothing.no_answer),
            (0, 0, None)
        );
    });
}

// REQ-SYNC-005
#[test]
fn a_remote_that_moved_before_the_push_is_told_from_one_that_refuses() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        let start = a.commit(&[("one", "1\n")], &[]);
        let ledger = RemoteRef::ledger();
        let write = |new: &_, expected: Option<&_>| {
            Change::write(RemoteRef::ledger(), Clone::clone(new), expected.cloned())
        };

        // Somebody made it, went on, or replaced and deleted a session.
        assert_eq!(b.commit(&[("one", "1\n")], &[]), start);
        b.publish(&start, None);
        let mine = a.commit(&[("mine", "1\n")], &[]);
        assert_eq!(a.push_one(write(&mine, None)), End::Moved);
        assert_eq!(a.fetch_ledger(None), start);
        let mine = a.commit(&[("mine", "1\n")], &[&start]);
        let theirs = b.commit(&[("theirs", "1\n")], &[&start]);
        b.publish(&theirs, Some(&start));
        assert_eq!(a.push_one(write(&mine, Some(&start))), End::Moved);
        assert_eq!(field.value(LEDGER), theirs.as_str());

        let name = session('7');
        let other = Change::write(name.clone(), mine.clone(), Some(start.clone()));
        assert_eq!(a.push_one(other.clone()), End::Moved);
        assert_eq!(
            a.push_one(Change::delete(name.clone(), start.clone()).unwrap()),
            End::Moved
        );
        assert_eq!(
            b.push_one(Change::write(name.clone(), theirs.clone(), None)),
            End::Taken
        );
        assert_eq!(a.push_one(other), End::Moved);
        assert_eq!(field.value(name.as_str()), theirs.as_str());

        // Now nothing moves, and the remote does not want it.
        a.fetch_ledger(None);
        let next = a.commit(&[("next", "1\n")], &[&theirs]);
        for hook in ["pre-receive", "update"] {
            field.remote_hook(hook, "echo complaint >&2; exit 1");
            let pushed = a.push(&[write(&next, Some(&theirs))]).unwrap();
            assert_eq!(pushed.ends, [(ledger.clone(), End::Refused)], "{hook}");
            assert!(matches!(pushed.at[0].refs[&ledger], Answer::NotTaken(_)));
            assert!(pushed.words.contains("complaint"));
            assert_eq!(
                a.push_one(Change::write(session('8'), next.clone(), None)),
                End::Refused
            );
            let gone = Change::delete(name.clone(), theirs.clone()).unwrap();
            assert_eq!(a.push_one(gone), End::Refused);
            std::fs::remove_file(format!("{}/hooks/{hook}", field.remote)).unwrap();
        }
        // A remote that keeps these names for itself, with and without showing them.
        for key in ["receive.hideRefs", "transfer.hideRefs"] {
            git(&field.remote, &["config", key, "refs/register"]);
            let is_seen = key == "receive.hideRefs";
            assert_eq!(a.ledger().is_some(), is_seen);
            let expected = is_seen.then_some(&theirs);
            let new = if is_seen { &next } else { &start };
            assert_eq!(a.push_one(write(new, expected)), End::Refused, "{key}");
            git(&field.remote, &["config", "--unset-all", key]);
        }
        assert_eq!(a.push_one(write(&next, Some(&theirs))), End::Taken);
    });
}

// REQ-LEDGER-001: what is expected takes the place of the check of Git that nothing is dropped.
#[test]
fn a_ledger_that_would_drop_records_is_not_pushed() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let start = a.commit(&[("one", "1\n")], &[]);
        a.publish(&start, None);
        let unrelated = a.commit(&[("two", "2\n")], &[]);
        let nowhere = register_core::ids::CommitId::new(&"d".repeat(40)).unwrap();
        for new in [&unrelated, &nowhere] {
            let change = Change::write(RemoteRef::ledger(), new.clone(), Some(start.clone()));
            let expected = start.clone();
            assert_eq!(
                a.push(&[change]),
                Err(TransportError::NotAfter { expected })
            );
        }
        assert_eq!(field.value(LEDGER), start.as_str());
        // The expected one can be any of the parents.
        let merged = a.commit(&[("one", "1\n"), ("two", "2\n")], &[&unrelated, &start]);
        a.publish(&merged, Some(&start));
        // A commit that is nowhere, where nothing is expected.
        let change = Change::write(session('7'), nowhere, None);
        assert_eq!(a.push_one(change), End::Refused);
    });
}

// REQ-SYNC-005, REQ-SYNC-009: acceptance (g). Git pushes to each URL, and looks at the first one for fetching alone.
#[test]
fn every_push_url_has_its_result() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (one, two) = (field.at("one.git"), field.at("two.git"));
        for path in [&one, &two] {
            git("/", &["clone", "-q", "--bare", &field.remote, path]);
        }
        let mut a = field.clone("a");
        for path in [&field.remote, &one, &two] {
            git(&a.code, &["config", "--add", "remote.origin.pushurl", path]);
        }
        let first = a.commit(&[("one", "1\n")], &[]);
        let ledger = RemoteRef::ledger();
        let pushed = a
            .push(&[Change::write(ledger.clone(), first.clone(), None)])
            .unwrap();
        assert_eq!(pushed.ends, [(ledger.clone(), End::Taken)]);
        let urls: Vec<&str> = pushed.at.iter().map(|at| at.url.as_str()).collect();
        assert_eq!(urls, [&field.remote, &one, &two]);

        // One of them refuses. The others have it, and to look at the first again is no proof that somebody moved it.
        crate::script(
            &format!("{one}/hooks/pre-receive"),
            "echo complaint >&2; exit 1",
        );
        let second = a.commit(&[("two", "2\n")], &[&first]);
        let change = Change::write(ledger.clone(), second.clone(), Some(first.clone()));
        let pushed = a.push(std::slice::from_ref(&change)).unwrap();
        assert_eq!(pushed.ends, [(ledger.clone(), End::Refused)]);
        let taken = Answer::Taken(Taken::Forwarded);
        let answers: Vec<&Answer> = pushed.at.iter().map(|at| &at.refs[&ledger]).collect();
        assert_eq!((answers[0], answers[2]), (&taken, &taken));
        assert!(matches!(answers[1], Answer::NotTaken(_)));
        assert_eq!(pushed.no_answer, None);
        let values = [&field.remote, &one, &two].map(|path| value(path, LEDGER));
        assert_eq!(values, [&second, &first, &second].map(|id| id.as_str()));

        // One is not there. Git does not try those after it.
        std::fs::remove_dir_all(&one).unwrap();
        let third = a.commit(&[("three", "3\n")], &[&second]);
        let pushed = a
            .push(&[Change::write(
                ledger.clone(),
                third.clone(),
                Some(second.clone()),
            )])
            .unwrap();
        assert_eq!(pushed.ends, [(ledger.clone(), End::Refused)]);
        assert_eq!(pushed.at.len(), 1);
        assert_eq!(pushed.no_answer, Some(NoAnswer::NoRepository));
        assert_eq!(value(&two, LEDGER), second.as_str());
    });
}

// REQ-SYNC-005: where the URL to look at gives no answer, what the push did elsewhere is told.
#[test]
fn a_push_is_told_although_the_look_after_it_fails() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let refusing = field.at("refusing.git");
        git("/", &["clone", "-q", "--bare", &field.remote, &refusing]);
        crate::script(&format!("{refusing}/hooks/pre-receive"), "exit 1");
        let mut a = field.clone("a");
        for path in [&field.remote, &refusing] {
            git(&a.code, &["config", "--add", "remote.origin.pushurl", path]);
        }
        git(
            &a.code,
            &["config", "remote.origin.url", &field.at("nowhere")],
        );
        let one = a.commit(&[("one", "1\n")], &[]);
        let ledger = RemoteRef::ledger();
        let pushed = a.push(&[Change::write(ledger.clone(), one.clone(), None)]);
        let pushed = pushed.unwrap();
        assert_eq!(pushed.ends, [(ledger.clone(), End::NotKnown)]);
        assert_eq!(pushed.no_answer, Some(NoAnswer::NoRepository));
        let taken = Answer::Taken(Taken::Created);
        assert_eq!(pushed.at.len(), 2);
        assert_eq!(pushed.at[0].refs[&ledger], taken);
        assert_ne!(pushed.at[1].refs[&ledger], taken);
        assert!(pushed.words.contains("nowhere"));
        assert_eq!(field.value(LEDGER), one.as_str());
    });
}

// REQ-SYNC-009: a look shows the ledger, the sessions and what is published.
#[test]
fn a_look_shows_what_the_remote_has() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let head = git(&field.remote, &["rev-parse", "main"]);
        let side = git(&field.remote, &["rev-parse", "side"]);
        let all = [Ask::Ref(RemoteRef::ledger()), Ask::Sessions, Ask::Heads];
        let before = a.footprint();
        let seen = a.look(&all).unwrap();
        assert!(seen.refs().is_empty());
        let heads: Vec<&str> = seen.heads().iter().map(|id| id.as_str()).collect();
        // The two branches by name, then the tag with its commit.
        assert_eq!(heads, [head.trim_end(), side.trim_end(), head.trim_end()]);

        a.publish(&one, None);
        let change = Change::write(session('7'), one.clone(), None);
        assert_eq!(a.push_one(change), End::Taken);
        let seen = a.look(&all).unwrap();
        assert_eq!(seen.at(&RemoteRef::ledger()), Some(&one));
        assert_eq!(seen.refs().len(), 2);
        assert_eq!(a.look(&[Ask::Sessions]).unwrap().refs().len(), 1);
        assert_same(&before, &a.footprint());
    });
}

// REQ-SYNC-009, REQ-SYNC-006: a branch with the name of the ledger at its end. Git lists it, ends as if the ledger were
// there, and takes it for the place of a push while there is no ledger. What was expected keeps it from being written.
#[test]
fn a_branch_that_is_called_like_the_ledger_is_no_ledger() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        let branch = format!("refs/heads/{LEDGER}");
        a.publish(&one, None);
        // The new ledger would even be a next commit of it.
        git(&field.remote, &["update-ref", &branch, one.as_str()]);
        git(&field.remote, &["update-ref", "-d", LEDGER]);
        assert_eq!(a.ledger(), None);
        let change = Change::write(RemoteRef::ledger(), two.clone(), None);
        assert_eq!(a.push_one(change), End::Refused);
        assert_eq!(
            (field.value(LEDGER), field.value(&branch)),
            (String::new(), one.as_str().to_string())
        );
        // With a ledger beside it Git does not know which of the two is meant, and pushes neither.
        git(&field.remote, &["update-ref", LEDGER, one.as_str()]);
        let change = Change::write(RemoteRef::ledger(), two, Some(one.clone()));
        let pushed = a.push(&[change]).unwrap();
        assert_eq!(pushed.ends[0].1, End::Refused);
        assert!(!pushed.words.is_empty());
        for name in [LEDGER, &branch] {
            assert_eq!(field.value(name), one.as_str());
        }
    });
}
