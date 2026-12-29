//! Answers that no real Git gives, or that say what Git is asked, from a machine in memory: those to a fetch.

use register_core::ids::CommitId;
use register_core::sync::transport::{Ask, Command, Offer, READ_SETTINGS, RemoteRef, What};
use register_host::fake::{Call, FakeHost};
use register_host::transport::{Fetched, NoAnswer, Transport, TransportError, Wanted, Words};
use register_host::{
    GitVersion, HostError, Layout, Limits, Locked, ObjectFormat, Output, Repo, StoreError,
};

use crate::{LEDGER, origin};

const SETTINGS: &str = "remote.origin.url\n/x\0";

pub fn layout() -> Layout {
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

pub fn answer(status: i32, stdout: &str) -> Result<Output, HostError> {
    Ok(Output {
        status,
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

pub fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

/// The same with a store that can be written.
fn machine_with_store() -> FakeHost {
    let mut host = machine();
    let packs = format!("{}/objects/pack", layout().store());
    host.create_dir(&packs).unwrap();
    host
}

/// A machine that answers one read of the configuration.
pub fn machine() -> FakeHost {
    let mut host = FakeHost::new();
    host.expect(
        Call::git(Repo::Code, &READ_SETTINGS, b""),
        answer(0, SETTINGS),
    );
    host
}

/// Says what a transport command prints.
pub fn expect(host: &mut FakeHost, what: What, answered: Result<Output, HostError>) {
    if matches!(&what, What::Fetch(..) | What::FetchCommit { .. }) {
        expect_store(
            host,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/register/tmp",
            ],
            "",
            0,
            "",
        );
    }
    let command = Command {
        hooks: Vec::new(),
        remote: origin(),
        what,
    };
    let args = command.args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    host.expect(Call::git(Repo::Code, &args, b""), answered);
}

pub fn expect_store(host: &mut FakeHost, args: &[&str], stdin: &str, status: i32, stdout: &str) {
    host.expect(
        Call::git(Repo::Store, args, stdin.as_bytes()),
        answer(status, stdout),
    );
}

/// Says that the store has a commit, or lacks it. A fetch asks that before it starts Git, and again when Git has ended.
pub fn expect_kind(host: &mut FakeHost, one: &CommitId, is_here: bool) {
    let found = if is_here { "commit 5" } else { "missing" };
    let check = ["cat-file", "--batch-check", "--buffer"];
    let id = one.as_str();
    expect_store(
        host,
        &check,
        &format!("{id}\n"),
        0,
        &format!("{id} {found}\n"),
    );
}

pub fn fetch(host: &mut FakeHost, one: &CommitId) -> Result<Fetched, TransportError> {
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

pub fn expect_look(host: &mut FakeHost, seen: Option<&CommitId>) {
    let look = What::Look(vec![Ask::Ref(RemoteRef::ledger())]);
    let line = seen.map_or(String::new(), |id| format!("{}\t{LEDGER}\n", id.as_str()));
    expect(host, look, answer(0, &line));
}

/// A fetch that ends well, and a store that lacks something.
fn fetched_in_part(one: &CommitId) -> FakeHost {
    let mut host = machine();
    let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
    expect_kind(&mut host, one, false);
    expect(&mut host, what, answer(0, ""));
    let whole = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
        one.as_str(),
    ];
    expect_kind(&mut host, one, true);
    expect_store(&mut host, &whole, "", 128, "");
    host
}

// REQ-SYNC-005, REQ-NFR-006: why there is no answer is read from what Git wrote, before a user name that is a word of it is
// taken away.
#[test]
fn a_user_name_in_the_words_of_git_does_not_change_the_reason() {
    let mut host = FakeHost::new();
    let settings = "remote.origin.url\nssh://repository@host/x\0";
    host.expect(
        Call::git(Repo::Code, &READ_SETTINGS, b""),
        answer(0, settings),
    );
    let said = "fatal: '/x' does not appear to be a git repository\nrepository@host: closed\n";
    let looked = Ok(Output {
        status: 128,
        stdout: Vec::new(),
        stderr: said.as_bytes().to_vec(),
    });
    let asked = vec![Ask::Ref(RemoteRef::ledger())];
    expect(&mut host, What::Look(asked.clone()), looked);
    let layout = layout();
    let looked = Transport::new(&mut host, &layout).look(&origin(), &asked);
    let shown = "fatal: '/x' does not appear to be a git \nhost: closed\n".to_string();
    let expected = TransportError::Unreachable {
        why: NoAnswer::NoRepository,
        words: Words::Passed(shown),
    };
    assert_eq!(looked, Err(expected));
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
        expect_kind(&mut host, &one, false);
        expect(
            &mut host,
            What::Fetch(RemoteRef::ledger(), offer),
            answer(0, ""),
        );
        expect_kind(&mut host, &one, true);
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
        let mut host = machine_with_store();
        let ledger = RemoteRef::ledger;
        expect_kind(&mut host, &one, false);
        expect(
            &mut host,
            What::Fetch(ledger(), Offer::Tip(tip.clone())),
            answer(0, ""),
        );
        let after_tip = [&walk[..], &["--not", tip.as_str()]].concat();
        expect_kind(&mut host, &one, true);
        expect_store(&mut host, &after_tip, "", 128, "");
        let gap = format!("?{}\n", "c".repeat(40));
        expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &gap);
        expect_look(&mut host, Some(&one));
        expect(
            &mut host,
            What::Fetch(ledger(), Offer::Alone),
            answer(1, ""),
        );
        // Without the commit nothing is gone through.
        expect_kind(&mut host, &one, status == 0);
        if status == 0 {
            expect_store(&mut host, &walk, "", 0, "");
        }
        // It may have been here before, so in both cases the remote has to show it still.
        expect_look(&mut host, Some(&one));
        assert_eq!(fetch_after(&mut host, &one, Some(&tip)), expected);
    }
}

// REQ-SYNC-005: the store can become one that cannot be written between two commands, and it is named then as well.
#[test]
fn a_store_that_is_lost_meanwhile_is_named() {
    let one = commit('a');
    let ids = format!("{}\n", one.as_str());
    let directory = format!("{}/objects", layout().store());
    let expected = Err(TransportError::StoreNotWritten { directory });
    // What only the code repository has cannot be copied.
    let mut host = fetched_in_part(&one);
    expect_store(&mut host, &LIST, &ids, 0, &ids);
    expect_store(&mut host, &MEASURE, &ids, 0, "commit 200\n");
    let check = ["cat-file", "--batch-check", "--buffer"];
    let missing = format!("{} missing\n", one.as_str());
    expect_store(&mut host, &check, &ids, 0, &missing);
    expect_store(
        &mut host,
        &["pack-objects", "--stdout", "-q"],
        &ids,
        0,
        "PACK",
    );
    expect_store(&mut host, &["index-pack", "--stdin"], "PACK", 128, "");
    assert_eq!(fetch(&mut host, &one), expected);
    // The last fetch, of everything, fails.
    let mut host = fetched_in_part(&one);
    let gap = format!("?{}\n", "c".repeat(40));
    expect_store(&mut host, &LIST, &ids, 0, &gap);
    expect_look(&mut host, Some(&one));
    let everything = What::Fetch(RemoteRef::ledger(), Offer::Alone);
    expect(&mut host, everything, answer(128, ""));
    expect_kind(&mut host, &one, false);
    assert_eq!(fetch(&mut host, &one), expected);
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
                words: Words::Passed(String::new()),
            }),
        ),
    ] {
        let mut host = machine_with_store();
        let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
        expect_kind(&mut host, &one, false);
        expect(&mut host, what, answer(128, ""));
        expect_look(&mut host, seen);
        assert_eq!(fetch(&mut host, &one), expected);
    }
}

// REQ-SYNC-007, REQ-NFR-004, DECISIONS D93: by its ID a commit is fetched in one connection, also when the code repository had all or a
// part of it, and the ref is asked for only when that failed.
#[test]
fn a_fetch_by_id_looks_only_when_it_failed() {
    let (one, other) = (commit('a'), commit('b'));
    let name = RemoteRef::ledger();
    let fetching = |is_alone| What::FetchCommit {
        commit: commit('a'),
        is_alone,
    };
    let walk = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
        one.as_str(),
    ];
    let ended = |mut host: FakeHost, expected: Result<Fetched, TransportError>| {
        let layout = layout();
        let mut transport = Transport::new(&mut host, &layout);
        let limits = Limits::default();
        let fetched = transport.fetch_commit(&origin(), (&name, &one), Locked::Held, limits);
        assert_eq!(fetched, expected);
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    };
    let mut host = machine();
    expect(&mut host, fetching(false), answer(0, ""));
    expect_kind(&mut host, &one, true);
    expect_store(&mut host, &walk, "", 0, "");
    ended(host, Ok(Fetched::Whole));

    // A part of it was among the code.
    let mut host = machine();
    expect(&mut host, fetching(false), answer(0, ""));
    expect_kind(&mut host, &one, false);
    let (id, gap) = (
        format!("{}\n", one.as_str()),
        format!("?{}\n", "c".repeat(40)),
    );
    expect_store(&mut host, &LIST, &id, 0, &gap);
    expect(&mut host, fetching(true), answer(1, ""));
    expect_kind(&mut host, &one, true);
    expect_store(&mut host, &walk, "", 0, "");
    ended(host, Ok(Fetched::Whole));

    for (seen, expected) in [
        (None, Ok(Fetched::Missing)),
        (Some(&other), Ok(Fetched::Moved)),
        (
            Some(&one),
            Err(TransportError::NotFetched {
                commit: one.clone(),
                words: Words::Passed(String::new()),
            }),
        ),
    ] {
        let mut host = machine_with_store();
        expect(&mut host, fetching(false), answer(1, ""));
        expect_look(&mut host, seen);
        ended(host, expected);
    }
}

// REQ-NFR-008: which files are transcripts has an answer for each tree, or nothing is copied.
#[test]
fn every_tree_has_to_be_answered() {
    let [one, tree, file] = ['a', 'b', 'c'].map(|digit| digit.to_string().repeat(40));
    let of_tree = format!("{tree}:transcript\n");
    for printed in ["", "blob 100000\nblob 1\n"] {
        let one = CommitId::new(&one).unwrap();
        let name = crate::session('7');
        let mut host = machine();
        let what = What::Fetch(name.clone(), Offer::Nothing);
        expect_kind(&mut host, &one, false);
        expect(&mut host, what, answer(0, ""));
        expect_kind(&mut host, &one, false);
        let ids = format!("{}\n{tree}\n{file}\n", one.as_str());
        expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &ids);
        let sizes = "commit 200\ntree 40\nblob 100000\n";
        expect_store(&mut host, &MEASURE, &ids, 0, sizes);
        expect_store(&mut host, &MEASURE, &of_tree, 0, printed);
        let wanted = Wanted {
            name: &name,
            commit: &one,
            tip: None,
        };
        let layout = layout();
        let mut transport = Transport::new(&mut host, &layout);
        let failed = transport.fetch(&origin(), wanted, Locked::Held, Limits::default());
        let operation = "cat-file";
        let expected = StoreError::Unexpected { operation };
        assert_eq!(failed, Err(TransportError::Store(expected)));
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    }
}

// REQ-NFR-004, REQ-NFR-009: nothing is downloaded again when the store turns out to have all of it. Here a writer who was
// at work before has ended meanwhile.
#[test]
fn a_gap_that_is_filled_needs_no_other_fetch() {
    let one = commit('a');
    let file = "b".repeat(40);
    let ids = format!("{}\n{file}\n", one.as_str());
    let mut host = fetched_in_part(&one);
    expect_store(&mut host, &LIST, &format!("{}\n", one.as_str()), 0, &ids);
    expect_store(&mut host, &MEASURE, &ids, 0, "commit 200\nblob 1\n");
    let check = ["cat-file", "--batch-check", "--buffer"];
    let here = format!("{} commit 200\n{file} blob 1\n", one.as_str());
    expect_store(&mut host, &check, &ids, 0, &here);
    expect_kind(&mut host, &one, true);
    let walk = [
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--quiet",
        one.as_str(),
    ];
    expect_store(&mut host, &walk, "", 0, "");
    expect_look(&mut host, Some(&one));
    assert_eq!(fetch(&mut host, &one), Ok(Fetched::Whole));
}

// REQ-SYNC-005, REQ-NFR-004, DECISIONS D93: the remote is asked again only when the store had the commit before the fetch, and
// what it says then decides.
#[test]
fn a_commit_that_was_here_is_looked_for_again() {
    let (one, other) = (commit('a'), commit('b'));
    for (seen, expected) in [
        (Some(&one), Fetched::Whole),
        (Some(&other), Fetched::Moved),
        (None, Fetched::Missing),
    ] {
        let mut host = machine();
        expect_kind(&mut host, &one, true);
        let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
        expect(&mut host, what, answer(0, ""));
        expect_kind(&mut host, &one, true);
        let walk = [
            "-c",
            "core.commitGraph=false",
            "rev-list",
            "--objects",
            "--quiet",
            one.as_str(),
        ];
        expect_store(&mut host, &walk, "", 0, "");
        expect_look(&mut host, seen);
        assert_eq!(fetch(&mut host, &one), Ok(expected));
    }
}
