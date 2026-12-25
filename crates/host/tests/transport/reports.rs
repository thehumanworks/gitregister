//! What the store is asked before a push, and how a result is read. The lines are as Git 2.56.1 and 2.34.8 both print
//! them.

use register_core::ids::CommitId;
use register_core::sync::transport::{Answer, Ask, Change, RemoteRef, Taken, What};
use register_host::fake::{Call, FakeHost};
use register_host::transport::{End, NoAnswer, PARTIAL, Pushed, Transport, TransportError};
use register_host::{HostError, Locked, Output, Repo};

use crate::answers::{answer, commit, expect, expect_store, layout, machine};
use crate::{Field, LEDGER, each_git, origin, passed, script, session};

/// The line of a change that was taken, or of one that was not.
fn line(flag: char, change: &Change, words: &str) -> String {
    let source = change.new_value().map(|id| format!("{}^0", id.as_str()));
    let source = source.unwrap_or_default();
    format!("{flag}\t{source}:{}\t{words}\n", change.name().as_str())
}

/// A machine that answers the read of the configuration, and that this is no partial clone.
fn full_clone() -> FakeHost {
    let mut host = machine();
    let question = ["config", "--get-regexp", PARTIAL];
    host.expect(Call::git(Repo::Code, &question, b""), answer(1, ""));
    host
}

/// Says that the store has these commits and lacks the others.
fn expect_measured(host: &mut FakeHost, asked: &[(&CommitId, bool)]) {
    let ids = asked.iter().map(|(id, _)| format!("{}\n", id.as_str()));
    let found = asked.iter().map(|(id, is_here)| match is_here {
        true => format!("{} commit 5\n", id.as_str()),
        false => format!("{} missing\n", id.as_str()),
    });
    let check = ["cat-file", "--batch-check", "--buffer"];
    let (ids, found): (String, String) = (ids.collect(), found.collect());
    expect_store(host, &check, &ids, 0, &found);
}

const WALK: [&str; 5] = [
    "-c",
    "core.commitGraph=false",
    "rev-list",
    "--objects",
    "--quiet",
];

fn expect_walk(host: &mut FakeHost, rest: &[&str], status: i32, printed: &str) {
    expect_store(host, &[&WALK, rest].concat(), "", status, printed);
}

fn push(host: &mut FakeHost, changes: &[Change]) -> Result<Pushed, TransportError> {
    let layout = layout();
    let pushed = Transport::new(host, &layout).push(&origin(), changes.to_vec(), None);
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    pushed
}

// REQ-SYNC-005: a push that says nothing about the ref did nothing, whatever its status.
#[test]
fn a_status_of_zero_is_no_success() {
    let mut host = full_clone();
    let new = commit('b');
    let change = Change::write(RemoteRef::ledger(), new.clone(), None);
    expect_measured(&mut host, &[(&new, true)]);
    expect_walk(&mut host, &[new.as_str()], 0, "");
    expect(
        &mut host,
        What::Push(vec![change.clone()]),
        answer(0, "To /x\nDone\n"),
    );
    let look = What::Look(vec![Ask::Ref(RemoteRef::ledger())]);
    let line = format!("{}\t{LEDGER}\n", commit('c').as_str());
    expect(&mut host, look, answer(0, &line));
    let pushed = push(&mut host, &[change]).unwrap();
    assert_eq!(pushed.ends, [(RemoteRef::ledger(), End::Moved)]);
    assert_eq!(pushed.no_answer, None);
}

/// A new session, two that are replaced, and one that goes.
fn four_changes() -> ([CommitId; 5], Vec<Change>) {
    let ids = ['a', 'b', 'c', 'd', 'e'].map(commit);
    let [a, b, c, new, other] = &ids;
    let changes = vec![
        Change::write(session('6'), new.clone(), None),
        Change::write(session('7'), other.clone(), Some(a.clone())),
        Change::write(session('8'), new.clone(), Some(b.clone())),
        Change::delete(session('9'), c.clone()).unwrap(),
    ];
    (ids, changes)
}

// REQ-STORE-004, DECISIONS D45: Git has a reason to fetch during a push when it does not find what a ref is moved from. One
// question is asked for all changes, and one look goes through all new sessions.
#[test]
fn a_ref_is_replaced_only_when_its_old_value_is_here() {
    let ([a, b, _, new, other], changes) = four_changes();
    for (lacks, has_a) in [(('8', &b), true), (('7', &a), false)] {
        let mut host = full_clone();
        let asked = [
            (&a, has_a),
            (&b, !has_a),
            (&new, true),
            (&other, true),
            (&new, true),
        ];
        expect_measured(&mut host, &asked);
        let (name, expected) = (session(lacks.0), lacks.1.clone());
        let failed = Err(TransportError::NotInStore { name, expected });
        assert_eq!(push(&mut host, &changes), failed);
    }
    let mut host = full_clone();
    let asked = [&a, &b, &new, &other, &new].map(|id| (id, true));
    expect_measured(&mut host, &asked);
    let all = [new.as_str(), other.as_str(), new.as_str()];
    expect_walk(&mut host, &all, 0, "");
    let report = [
        "To /x\n",
        &line('*', &changes[0], "[new reference]"),
        &line('+', &changes[1], "aaaaaaa...eeeeeee (forced update)"),
        &line(' ', &changes[2], "bbbbbbb..ddddddd"),
        &line('-', &changes[3], "[deleted]"),
        "Done\n",
    ];
    let pushing = What::Push(changes.clone());
    expect(&mut host, pushing, answer(0, &report.concat()));
    let pushed = push(&mut host, &changes).unwrap();
    assert!(pushed.ends.iter().all(|(_, end)| *end == End::Taken));
    let answers: Vec<&Answer> = pushed.at[0].refs.values().collect();
    let taken = [
        Taken::Created,
        Taken::Replaced,
        Taken::Forwarded,
        Taken::Deleted,
    ]
    .map(Answer::Taken);
    assert_eq!(answers, taken.iter().collect::<Vec<_>>());
}

// REQ-SYNC-005, DECISIONS D51: where the look at all of them finds a gap, each is looked at up to the value that it is moved
// from. A gap before that is none.
#[test]
fn a_gap_is_looked_for_in_each_session() {
    let ([a, b, _, new, other], changes) = four_changes();
    for last in [
        (0, "", None),
        (128, "?x\n", Some("x".to_string())),
        (128, "", None),
    ] {
        let mut host = full_clone();
        let asked = [&a, &b, &new, &other, &new].map(|id| (id, true));
        expect_measured(&mut host, &asked);
        let all = [new.as_str(), other.as_str(), new.as_str()];
        expect_walk(&mut host, &all, 128, "");
        expect_walk(&mut host, &[new.as_str()], 0, "");
        let replaced = [other.as_str(), "--not", a.as_str()];
        expect_walk(&mut host, &replaced, 0, "");
        let replaced = [new.as_str(), "--not", b.as_str()];
        let (status, printed, missing) = last;
        expect_walk(&mut host, &replaced, status, "");
        if status == 0 {
            let pushing = What::Push(changes.clone());
            expect(&mut host, pushing, answer(128, ""));
            let asked = ['6', '7', '8', '9'].map(|digit| Ask::Ref(session(digit)));
            expect(&mut host, What::Look(asked.to_vec()), answer(0, ""));
            assert!(push(&mut host, &changes).is_ok());
            continue;
        }
        let replaced = [&["--missing=print"], &replaced[..]].concat();
        expect_walk(&mut host, &replaced, 0, printed);
        let failed = TransportError::NotWhole {
            name: session('8'),
            commit: new.clone(),
            missing,
        };
        assert_eq!(push(&mut host, &changes), Err(failed));
    }
}

// REQ-SYNC-005: what the push reported is told although the look after it has no answer, whatever the reason.
#[test]
fn a_look_that_fails_takes_no_result_away() {
    let one = commit('a');
    let changes = vec![
        Change::write(session('7'), one.clone(), None),
        Change::write(session('8'), one.clone(), None),
    ];
    let before = || {
        let mut host = full_clone();
        expect_measured(&mut host, &[(&one, true), (&one, true)]);
        expect_walk(&mut host, &[one.as_str(), one.as_str()], 0, "");
        host
    };
    let killed = || HostError::Killed {
        program: "git".to_string(),
        signal: 9,
    };
    for (looked, why) in [
        (answer(128, ""), NoAnswer::Other),
        (Err(killed()), NoAnswer::Other),
        (
            Ok(Output {
                status: 128,
                stdout: Vec::new(),
                stderr: b"fatal: could not read Username: terminal prompts disabled".to_vec(),
            }),
            NoAnswer::PasswordWanted,
        ),
    ] {
        let mut host = before();
        let report = [
            "To /x\n",
            &line('*', &changes[0], "[new reference]"),
            &line('!', &changes[1], "[remote rejected] (hook declined)"),
            "Done\n",
        ];
        let pushing = What::Push(changes.clone());
        let said_by_look = looked
            .as_ref()
            .map_or(Vec::new(), |output| output.stderr.clone());
        let mut reported = answer(1, &report.concat()).unwrap();
        reported.stderr = b"no hook\n".to_vec();
        expect(&mut host, pushing, Ok(reported));
        expect(&mut host, What::Look(vec![Ask::Ref(session('8'))]), looked);
        let pushed = push(&mut host, &changes).unwrap();
        let ends = [(session('7'), End::Taken), (session('8'), End::NotKnown)];
        assert_eq!(pushed.ends, ends);
        assert_eq!(pushed.no_answer, Some(why));
        assert_eq!(pushed.at.len(), 1);
        // What both said is there for a person.
        let said = [b"no hook\n".to_vec(), said_by_look].concat();
        assert_eq!(passed(&pushed.words).as_bytes(), said);
    }
    // Where the push reported nothing either, there is nothing to tell.
    let mut host = before();
    expect(&mut host, What::Push(changes.clone()), answer(128, ""));
    let asked = [session('7'), session('8')].map(Ask::Ref);
    expect(&mut host, What::Look(asked.to_vec()), Err(killed()));
    let pushed = push(&mut host, &changes);
    assert_eq!(pushed, Err(TransportError::Host(killed())));
}

// REQ-NFR-008: who has the lock is asked for no more than is needed: whether this is a partial clone counts only for a
// caller who does not have it, and when the configuration cannot be read nobody knows.
#[test]
fn a_caller_with_the_lock_is_not_asked_about_the_clone() {
    let gone = Change::delete(session('9'), commit('c')).unwrap();
    let report = format!("To /x\n{}Done\n", line('-', &gone, "[deleted]"));
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut host = machine();
        let pushing = What::Push(vec![gone.clone()]);
        expect(&mut host, pushing, answer(0, &report));
        let layout = layout();
        let mut transport = Transport::new(&mut host, &layout);
        let pushed = transport.push(&origin(), vec![gone.clone()], Some(lock));
        assert_eq!(pushed.unwrap().ends[0].1, End::Taken);
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    }
    let mut host = machine();
    let question = ["config", "--get-regexp", PARTIAL];
    host.expect(Call::git(Repo::Code, &question, b""), answer(3, ""));
    let operation = "config";
    let failed = HostError::GitFailed {
        operation,
        status: 3,
    };
    let expected = Err(TransportError::Host(failed));
    assert_eq!(push(&mut host, &[gone]), expected);
}

// REQ-SYNC-005, DECISIONS D51: a line that is not about what was asked is no success, whatever its flag says. A Git that
// prints such a line stands in for the real one, and the remote is as it was.
#[test]
fn a_line_that_does_not_fit_the_change_is_no_success() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        a.publish(&one, None);
        let kept = Change::write(session('7'), one.clone(), None);
        assert_eq!(a.push_one(kept), End::Taken);
        let answer = field.at("answer");
        let body = format!(
            "for arg; do [ \"$arg\" = push ] && exec cat '{answer}'; done
            exec '{}' \"$@\"",
            field.real_git()
        );
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let mut there = field.open_with(&a.code, &[("PATH", &path)]);
        let write = |name, new: &CommitId, old| Change::write(name, new.clone(), old);
        let ledger = RemoteRef::ledger;
        let update = write(ledger(), &two, Some(one.clone()));
        let delete = |digit| Change::delete(session(digit), one.clone()).unwrap();
        for (asked, printed, end) in [
            // What fits is taken, so that the lines below fail for nothing else.
            (&update, line(' ', &update, "a..b"), End::Taken),
            (&update, line('=', &update, "[up to date]"), End::Taken),
            (
                &delete('7'),
                line('-', &delete('7'), "[deleted]"),
                End::Taken,
            ),
            (&update, format!("-\t:{LEDGER}\t[deleted]\n"), End::Refused),
            (
                &update,
                line(' ', &write(ledger(), &one, None), "a..b"),
                End::Refused,
            ),
            (&update, line('*', &update, "[new reference]"), End::Refused),
            (
                &update,
                line(' ', &write(session('7'), &two, None), "a..b"),
                End::Refused,
            ),
            (
                &delete('7'),
                line(' ', &write(session('7'), &two, None), "a..b"),
                End::Refused,
            ),
            (
                &delete('7'),
                line('=', &delete('7'), "[up to date]"),
                End::Refused,
            ),
            (
                &delete('7'),
                line('-', &delete('8'), "[deleted]"),
                End::Refused,
            ),
        ] {
            let report = format!("To {}\n{printed}Done\n", field.url());
            std::fs::write(&answer, &report).unwrap();
            assert_eq!(there.push_one(asked.clone()), end, "{asked:?} {printed}");
        }
    });
}
