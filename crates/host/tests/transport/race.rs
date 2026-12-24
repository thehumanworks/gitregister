//! A remote that changes while a push runs. Git then says no in other words than before, and in the words that it has for
//! the refusal of a hook, so only a second look tells the two apart.

use register_core::ids::CommitId;
use register_core::sync::transport::{Answer, Change, RemoteRef, Taken};
use register_host::transport::End;

use crate::{Clone, Field, each_git, session};

/// Holds each push at the remote until both have come, so that both have looked at the old value.
fn hold_until_both_are_there(field: &Field) {
    let gate = field.at("gate");
    let body = format!(
        "cat > /dev/null; : > '{gate}'/$$; i=0
        while [ \"$(ls '{gate}' | wc -l)\" -lt 2 ] && [ $i -lt 3000 ]; do sleep 0.02; i=$((i + 1)); done"
    );
    field.remote_hook("pre-receive", &body);
    // A remote gives up when a ref is locked for a tenth of a second, which on a busy machine is before the other push is
    // done, and then still shows the old value. This one waits. The last test here is about a refusal for a moment.
    let key = "core.filesRefLockTimeout";
    crate::git(&field.remote, &["config", key, "-1"]);
}

/// Pushes both changes at once. One is taken and the other finds that the ref moved. Gives the number of the first.
fn race(field: &Field, clones: [&mut Clone; 2], changes: [Change; 2]) -> usize {
    let gate = field.at("gate");
    let _ = std::fs::remove_dir_all(&gate);
    std::fs::create_dir(&gate).unwrap();
    let ends = std::thread::scope(|scope| {
        let mut runs = clones.into_iter().zip(&changes);
        let mut start = || {
            let (clone, change) = runs.next().unwrap();
            scope.spawn(|| clone.push_one(change.clone()))
        };
        let started = [start(), start()];
        started.map(|run| run.join().unwrap())
    });
    let winner = ends.iter().position(|end| *end == End::Taken).unwrap();
    assert_eq!(ends[1 - winner], End::Moved);
    let new = changes[winner].new_value().map_or("", CommitId::as_str);
    assert_eq!(field.value(changes[winner].name().as_str()), new);
    winner
}

// REQ-SYNC-005: acceptance (d), 20 rounds.
#[test]
fn a_remote_that_moves_during_the_push_is_no_refusal() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        hold_until_both_are_there(&field);
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        for round in 0..5 {
            let name = session(['1', '2', '3', '4', '5'][round]);
            let mut expected = None;
            // Creating, replacing, and one that deletes what the other replaces.
            for step in ["create", "replace", "replace again", "delete"] {
                // Both stores get both, because the one that wins is what is replaced next.
                let made = |by| {
                    let text = format!("{by} {round} {step}\n");
                    let [one, same] =
                        [&a, &b].map(|clone| clone.commit(&[("transcript", &text)], &[]));
                    assert_eq!(one, same);
                    one
                };
                let (mine, theirs) = (made("a"), made("b"));
                let write = |new| Change::write(name.clone(), new, expected.clone());
                let first = match (step, &expected) {
                    ("delete", Some(old)) => Change::delete(name.clone(), old.clone()).unwrap(),
                    _ => write(mine),
                };
                let changes = [first, write(theirs)];
                let new = changes.clone().map(|change| change.new_value().cloned());
                let winner = race(&field, [&mut a, &mut b], changes);
                expected = new[winner].clone();
            }
        }
    });
}

// REQ-SYNC-005: the ledger, whose loser merges and goes on, so that no commit is lost.
#[test]
fn of_two_ledgers_one_wins_and_the_other_can_merge() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        let ledger = RemoteRef::ledger;
        let mut old = a.commit(&[("start", "0\n")], &[]);
        a.publish(&old, None);
        b.fetch_ledger(None);
        hold_until_both_are_there(&field);
        for round in 0..4 {
            let text = format!("{round}\n");
            let commits = [
                a.commit(&[("a", &text)], &[&old]),
                b.commit(&[("b", &text)], &[&old]),
            ];
            let changes = commits
                .clone()
                .map(|new| Change::write(ledger(), new, Some(old.clone())));
            let winner = race(&field, [&mut a, &mut b], changes);
            let (won, lost) = if winner == 0 {
                (&mut a, &mut b)
            } else {
                (&mut b, &mut a)
            };
            let theirs = lost.fetch_ledger(Some(&old));
            assert_eq!(theirs, commits[winner]);
            let merged = lost.commit(&[("m", &text)], &[&theirs, &commits[1 - winner]]);
            // Alone it would wait for another.
            std::fs::write(field.at("gate/none"), "").unwrap();
            lost.publish(&merged, Some(&theirs));
            assert_eq!(won.fetch_ledger(Some(&theirs)), merged);
            old = merged;
        }
        let count = crate::git(&field.remote, &["rev-list", "--count", old.as_str()]);
        assert_eq!(count, "13\n");
    });
}

// REQ-SYNC-005, DECISIONS D45: a remote can refuse a ref for a moment that nobody moved. The caller then makes the push of
// that ref once more, and nothing is asked about the others.
#[test]
fn a_refusal_for_a_moment_can_be_tried_again() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        // The remote and a second URL. The one refuses session 8 once, the other refuses session 9 once.
        let second = field.at("second.git");
        crate::git("/", &["clone", "-q", "--bare", &field.remote, &second]);
        for path in [&field.remote, &second] {
            crate::git(&a.code, &["config", "--add", "remote.origin.pushurl", path]);
        }
        for (path, digits) in [(&field.remote, "88"), (&second, "99")] {
            let body = format!(
                "case $1 in */{digits}/*) [ -e '{path}/once' ] || {{ : > '{path}/once'; exit 1; }};; esac"
            );
            crate::script(&format!("{path}/hooks/update"), &body);
        }
        let (real, calls) = (field.real_git(), field.at("calls"));
        let body = format!(
            "for arg; do [ \"$arg\" = ls-remote ] && echo \"$*\" >> '{calls}'; done; exec '{real}' \"$@\""
        );
        crate::script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let mut a = field.open_with(&a.code, &[("PATH", &path)]);

        let write = |digit| Change::write(session(digit), one.clone(), None);
        let pushed = a.push(&['7', '8', '9'].map(write)).unwrap();
        let ends = |pushed: &register_host::transport::Pushed| -> Vec<End> {
            pushed.ends.iter().map(|(_, end)| *end).collect()
        };
        assert_eq!(ends(&pushed), [End::Taken, End::Refused, End::Refused]);
        // Which URL it was is told for each ref.
        let taken = |at: usize, digit| {
            let answer = &pushed.at[at].refs[&session(digit)];
            matches!(answer, Answer::Taken(_))
        };
        assert_eq!((taken(0, '8'), taken(1, '8')), (false, true));
        assert_eq!((taken(0, '9'), taken(1, '9')), (true, false));
        let looks = std::fs::read_to_string(&calls).unwrap();
        assert_eq!(looks.lines().count(), 1);
        assert!(!looks.contains(session('7').as_str()));

        // The same changes once more. The URL that has one already says so.
        let pushed = a.push(&['8', '9'].map(write)).unwrap();
        assert_eq!(ends(&pushed), [End::Taken, End::Taken]);
        let answer = &pushed.at[1].refs[&session('8')];
        assert_eq!(*answer, Answer::Taken(Taken::AlreadyThere));
        assert_eq!(std::fs::read_to_string(&calls).unwrap(), looks);
        for path in [&field.remote, &second] {
            for digit in ['7', '8', '9'] {
                let value = crate::value(path, session(digit).as_str());
                assert_eq!(value, one.as_str());
            }
        }
    });
}
