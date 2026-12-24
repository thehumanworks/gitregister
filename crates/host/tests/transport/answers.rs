//! Answers that no real Git gives, or that say what Git is asked, from a machine in memory.

use register_core::ids::CommitId;
use register_core::sync::transport::{Ask, Change, Command, Offer, READ_SETTINGS, RemoteRef, What};
use register_host::fake::{Call, FakeHost};
use register_host::transport::{End, Fetched, NoAnswer, Transport, TransportError, Wanted};
use register_host::{
    GitVersion, HostError, Layout, Limits, Locked, ObjectFormat, Output, Repo, StoreError,
};

use crate::{LEDGER, origin, session};

const SETTINGS: &str = "remote.origin.url\n/x\0";

fn layout() -> Layout {
    Layout {
        common_dir: "/code/.git".to_string(),
        git_dir: "/code/.git".to_string(),
        worktree: Some("/code".to_string()),
        is_bare: false,
        object_format: ObjectFormat::Sha1,
        git_version: GitVersion {
            major: 2,
            minor: 50,
        },
    }
}

fn answer(status: i32, stdout: &str) -> Result<Output, HostError> {
    Ok(Output {
        status,
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

pub fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

/// A machine that answers one read of the configuration.
fn machine() -> FakeHost {
    let mut host = FakeHost::new();
    host.expect(
        Call::git(Repo::Code, &READ_SETTINGS, b""),
        answer(0, SETTINGS),
    );
    host
}

/// Says what a transport command prints.
fn expect(host: &mut FakeHost, what: What, answered: Result<Output, HostError>) {
    let command = Command {
        hooks: Vec::new(),
        remote: origin(),
        what,
    };
    let args = command.args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    host.expect(Call::git(Repo::Code, &args, b""), answered);
}

fn expect_store(host: &mut FakeHost, args: &[&str], stdin: &str, status: i32, stdout: &str) {
    host.expect(
        Call::git(Repo::Store, args, stdin.as_bytes()),
        answer(status, stdout),
    );
}

fn fetch(host: &mut FakeHost, one: &CommitId) -> Result<Fetched, TransportError> {
    fetch_after(host, one, None)
}

fn fetch_after(
    host: &mut FakeHost,
    one: &CommitId,
    tip: Option<&CommitId>,
) -> Result<Fetched, TransportError> {
    let name = RemoteRef::ledger();
    let wanted = Wanted {
        name: &name,
        commit: one,
        tip,
    };
    let layout = layout();
    let mut transport = Transport::new(host, &layout);
    let fetched = transport.fetch(&origin(), wanted, Locked::Held, Limits::default());
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    fetched
}

fn expect_look(host: &mut FakeHost, seen: Option<&CommitId>) {
    let look = What::Look(vec![Ask::Ref(RemoteRef::ledger())]);
    let line = seen.map_or(String::new(), |id| format!("{}\t{LEDGER}\n", id.as_str()));
    expect(host, look, answer(0, &line));
}

/// A fetch that ends well, and a store that lacks something.
fn fetched_in_part(one: &CommitId) -> FakeHost {
    let mut host = machine();
    let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
    expect(&mut host, what, answer(0, ""));
    let whole = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
        one.as_str(),
    ];
    expect_store(&mut host, &whole, "", 128, "");
    host
}

const LIST: [&str; 7] = [
    "-c",
    "core.commitGraph=false",
    "rev-list",
    "--objects",
    "--no-object-names",
    "--missing=print",
    "--stdin",
];
const MEASURE: [&str; 2] = ["cat-file", "--batch-check=%(objecttype) %(objectsize)"];

// REQ-NFR-008: a count that does not fit, or a size that is none, is no answer to go on with.
#[test]
fn an_answer_that_is_not_whole_is_an_error() {
    let one = commit('a');
    let ids = format!("{}\n{}\n", one.as_str(), "b".repeat(40));
    for sizes in [
        "commit 200\n",
        "commit 200\nblob x\n",
        "commit 200\nmissing\n",
        "commit 200\nblob 1\nblob 1\n",
    ] {
        let mut host = fetched_in_part(&one);
        expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &ids);
        expect_store(&mut host, &MEASURE, &ids, 0, sizes);
        let operation = "cat-file";
        let expected = StoreError::Unexpected { operation };
        assert_eq!(
            fetch(&mut host, &one),
            Err(TransportError::Store(expected)),
            "{sizes:?}"
        );
    }
    let mut host = fetched_in_part(&one);
    expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &ids);
    expect_store(&mut host, &MEASURE, &ids, 3, "commit 200\nblob 1\n");
    let operation = "cat-file";
    let expected = HostError::GitFailed {
        operation,
        status: 3,
    };
    assert_eq!(fetch(&mut host, &one), Err(TransportError::Host(expected)));
}

// REQ-SYNC-006, REQ-STORE-004: when the configuration cannot be read, nobody knows which hooks there are, or what the remote is.
#[test]
fn nothing_starts_without_the_configuration() {
    let mut host = FakeHost::new();
    host.expect(
        Call::git(Repo::Code, &READ_SETTINGS, b""),
        answer(3, SETTINGS),
    );
    let layout = layout();
    let seen = Transport::new(&mut host, &layout).look(&origin(), &[Ask::Heads]);
    let operation = "config";
    let expected = HostError::GitFailed {
        operation,
        status: 3,
    };
    assert_eq!(seen, Err(TransportError::Host(expected)));
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
}

// REQ-SYNC-005: a push that says nothing about the ref did nothing, whatever its status.
#[test]
fn a_status_of_zero_is_no_success() {
    let mut host = machine();
    let change = Change::write(RemoteRef::ledger(), commit('b'), None);
    expect(
        &mut host,
        What::Push(vec![change.clone()]),
        answer(0, "To /x\nDone\n"),
    );
    let look = What::Look(vec![Ask::Ref(RemoteRef::ledger())]);
    let line = format!("{}\t{LEDGER}\n", commit('c').as_str());
    expect(&mut host, look, answer(0, &line));
    let layout = layout();
    let pushed = Transport::new(&mut host, &layout).push(&origin(), vec![change]);
    let pushed = pushed.unwrap();
    assert_eq!(pushed.ends, [(RemoteRef::ledger(), End::Moved)]);
    assert_eq!(pushed.no_answer, None);
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
}

// REQ-NFR-004, REQ-NFR-009: Git goes through what is new since the tip and through nothing else. The ledger can be large,
// and most fetches bring a few records.
#[test]
fn after_a_tip_only_what_is_new_is_gone_through() {
    let (one, tip) = (commit('b'), commit('a'));
    let walk = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
    ];
    for (before, after) in [
        (None, vec![one.as_str()]),
        (Some(&tip), vec![one.as_str(), "--not", tip.as_str()]),
    ] {
        let mut host = machine();
        let offer = before.cloned().map_or(Offer::Nothing, Offer::Tip);
        expect(
            &mut host,
            What::Fetch(RemoteRef::ledger(), offer),
            answer(0, ""),
        );
        expect_store(&mut host, &[&walk[..], &after].concat(), "", 0, "");
        assert_eq!(fetch_after(&mut host, &one, before), Ok(Fetched::Whole));
    }
}

// REQ-NFR-009: when it is not whole after all, everything is fetched once more and gone through, also what the tip was
// thought to have. The status of that fetch says nothing.
#[test]
fn the_last_fetch_is_judged_by_all_of_the_store() {
    let (one, tip) = (commit('b'), commit('a'));
    let walk = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
        one.as_str(),
    ];
    for (status, expected) in [
        (0, Ok(Fetched::Whole)),
        (
            128,
            Err(TransportError::Incomplete {
                commit: one.clone(),
                missing: Some("c".repeat(40)),
            }),
        ),
    ] {
        let mut host = machine();
        let ledger = RemoteRef::ledger;
        expect(
            &mut host,
            What::Fetch(ledger(), Offer::Tip(tip.clone())),
            answer(0, ""),
        );
        let after_tip = [&walk[..], &["--not", tip.as_str()]].concat();
        expect_store(&mut host, &after_tip, "", 128, "");
        let gap = format!("?{}\n", "c".repeat(40));
        expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &gap);
        expect_look(&mut host, Some(&one));
        expect(
            &mut host,
            What::Fetch(ledger(), Offer::Alone),
            answer(1, ""),
        );
        expect_store(&mut host, &walk, "", status, "");
        if status != 0 {
            expect_look(&mut host, Some(&one));
        }
        assert_eq!(fetch_after(&mut host, &one, Some(&tip)), expected);
    }
}

// REQ-SYNC-009: a fetch that Git ended with an error can have sent all of a large ledger. It is not made again here.
#[test]
fn a_fetch_that_failed_is_not_made_twice() {
    let (one, other) = (commit('a'), commit('b'));
    for (seen, expected) in [
        (None, Ok(Fetched::Missing)),
        (Some(&other), Ok(Fetched::Moved)),
        (
            Some(&one),
            Err(TransportError::NotFetched {
                commit: one.clone(),
                words: String::new(),
            }),
        ),
    ] {
        let mut host = machine();
        let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
        expect(&mut host, what, answer(128, ""));
        expect_look(&mut host, seen);
        assert_eq!(fetch(&mut host, &one), expected);
    }
}

// REQ-STORE-004, DECISIONS D45: Git has a reason to fetch during a push when it does not find what a ref is moved from. One
// question is asked for all changes, and about those alone that replace something.
#[test]
fn a_ref_is_replaced_only_when_its_old_value_is_here() {
    let ids = ['a', 'b', 'c', 'd'].map(commit);
    let [a, b, c, new] = &ids;
    let changes = vec![
        Change::write(session('6'), new.clone(), None),
        Change::write(session('7'), new.clone(), Some(a.clone())),
        Change::write(session('8'), new.clone(), Some(b.clone())),
        Change::delete(session('9'), c.clone()).unwrap(),
    ];
    let asked = format!("{}\n{}\n", a.as_str(), b.as_str());
    let (has_a, has_b) = (
        format!("{} commit 5\n", a.as_str()),
        format!("{} commit 5\n", b.as_str()),
    );
    let check = ["cat-file", "--batch-check", "--buffer"];
    let layout = layout();
    for (found, lacks) in [
        (format!("{has_a}{} missing\n", b.as_str()), ('8', b)),
        (format!("{} missing\n{has_b}", a.as_str()), ('7', a)),
    ] {
        let mut host = machine();
        expect_store(&mut host, &check, &asked, 0, &found);
        let pushed = Transport::new(&mut host, &layout).push(&origin(), changes.clone());
        let (digit, expected) = (lacks.0, lacks.1.clone());
        let name = session(digit);
        assert_eq!(pushed, Err(TransportError::NotInStore { name, expected }));
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    }
    let mut host = machine();
    expect_store(&mut host, &check, &asked, 0, &format!("{has_a}{has_b}"));
    let line = |change: &Change| format!("+\tx:{}\tx\n", change.name().as_str());
    let report: String = changes.iter().map(line).collect();
    expect(
        &mut host,
        What::Push(changes.clone()),
        answer(0, &format!("To /x\n{report}Done\n")),
    );
    let pushed = Transport::new(&mut host, &layout).push(&origin(), changes);
    assert!(
        pushed
            .unwrap()
            .ends
            .iter()
            .all(|(_, end)| *end == End::Taken)
    );
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
}

// REQ-SYNC-005: what the push reported is told although the look after it has no answer, whatever the reason.
#[test]
fn a_look_that_fails_takes_no_result_away() {
    let one = commit('a');
    let changes = vec![
        Change::write(session('7'), one.clone(), None),
        Change::write(session('8'), one.clone(), None),
    ];
    let layout = layout();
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
        let mut host = machine();
        let report = format!(
            "To /x\n*\tx:{}\tx\n!\tx:{}\tx\nDone\n",
            session('7').as_str(),
            session('8').as_str()
        );
        expect(&mut host, What::Push(changes.clone()), answer(1, &report));
        expect(&mut host, What::Look(vec![Ask::Ref(session('8'))]), looked);
        let pushed = Transport::new(&mut host, &layout).push(&origin(), changes.clone());
        let pushed = pushed.unwrap();
        let ends = [(session('7'), End::Taken), (session('8'), End::NotKnown)];
        assert_eq!(pushed.ends, ends);
        assert_eq!(pushed.no_answer, Some(why));
        assert_eq!(pushed.at.len(), 1);
    }
    // Where the push reported nothing either, there is nothing to tell.
    let mut host = machine();
    expect(&mut host, What::Push(changes.clone()), answer(128, ""));
    let asked = [session('7'), session('8')].map(Ask::Ref);
    expect(&mut host, What::Look(asked.to_vec()), Err(killed()));
    let pushed = Transport::new(&mut host, &layout).push(&origin(), changes);
    assert_eq!(pushed, Err(TransportError::Host(killed())));
}
