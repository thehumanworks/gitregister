//! What a scan reads out of a reflog (ARCHITECTURE section 5.10).

mod support;

use register_core::ids::{CommitId, Time};
use register_core::scan::{Bound, Made, Origin, Reflog};
use support::{Rng, check};

/// How many entries the tests ask for, where that does not matter.
const MANY: usize = 10_000;

fn id(number: usize) -> CommitId {
    CommitId::new(&format!("{number:040x}")).unwrap()
}

fn from(at: u64) -> Bound {
    Bound::From(Time::new(at).unwrap())
}

fn made(commit: usize, at: u64, origin: Origin) -> Made {
    let (commit, at) = (id(commit), Time::new(at).unwrap());
    Made { commit, at, origin }
}

fn line(commit: usize, at: u64, message: &str) -> String {
    format!("{} {at} {message}\n", id(commit).as_str())
}

fn read(lines: &[String], bound: Bound, asked: usize) -> Reflog {
    Reflog::parse(lines.concat().as_bytes(), bound, asked)
}

// REQ-CAPTURE-007, REQ-LINK-007: the messages that Git 2.34.8 and 2.56.1 write, and some that others can.
#[test]
fn the_word_before_the_colon_says_whether_the_commit_was_made_here() {
    let cases: [(&[u8], bool); 43] = [
        (b"commit: one", true),
        (b"commit (initial): one", true),
        (b"commit (merge): one", true),
        (b"commit (cherry-pick): one", true),
        (b"commit (amend): one", true),
        // A commit without a subject: Git cuts the blank after the colon.
        (b"commit:", true),
        (b"commit (amend):", true),
        (b"commit: \xff\xfe", true),
        (b"commit: fast-forward", true),
        (b"cherry-pick: one", true),
        (b"cherry-pick (x): one", true),
        (b"cherry-pick: fast-forward now", true),
        (b"revert: Revert \"one\"", true),
        (b"revert: fast-forward", true),
        // It made none, and went on to one that was there.
        (b"cherry-pick: fast-forward", false),
        (b"merge side: Fast-forward", false),
        (b"merge side: Merge made by the 'ort' strategy.", false),
        (b"pull: Fast-forward", false),
        (b"pull: commit: one", false),
        (b"checkout: moving from commit to main", false),
        (b"clone: from commit", false),
        (b"reset: moving to HEAD~1", false),
        (b"branch: Created from main", false),
        (b"am: one", false),
        (b"rebase (start): checkout main", false),
        (b"rebase (pick): commit: one", false),
        (b"rebase (reword): one", false),
        (b"rebase: fast-forward", false),
        (b"rebase (continue): one", false),
        (b"rebase (finish): returning to refs/heads/main", false),
        (b"commit", false),
        (b"commit (amend)", false),
        (b"commit one", false),
        (b"commit-tool: one", false),
        (b"committed: one", false),
        (b"commit(amend): one", false),
        (b" commit: one", false),
        (b"Commit: one", false),
        (b"cherry-picked: one", false),
        (b"reverted: one", false),
        (b"my commit: one", false),
        (b"\xffcommit: one", false),
        (b"", false),
    ];
    for (message, expected) in cases {
        let what = String::from_utf8_lossy(message);
        let start = format!("{} 7 ", id(1).as_str());
        let printed = [start.as_bytes(), message, b"\n"].concat();
        let found = Reflog::parse(&printed, Bound::All, MANY).made;
        assert_eq!(found.len(), usize::from(expected), "{what}");
        let is_amend = message.starts_with(b"commit (amend)");
        let origin = match is_amend {
            true => Origin::Amend(None),
            false => Origin::New,
        };
        assert!(found.iter().all(|one| *one == made(1, 7, origin.clone())));
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-007: the commit that an amend replaced is that of the next older entry, whatever wrote that entry
// and whether it is within the bound.
#[test]
fn an_amend_replaced_the_commit_of_the_entry_before() {
    let lines = [
        line(6, 60, "commit (amend): again"),
        line(5, 50, "commit (amend): one"),
        line(4, 5, "rebase: fast-forward"),
        line(3, 40, "commit (amend): nothing new"),
        line(3, 40, "commit: one"),
        line(2, 30, "commit (amend): the oldest entry"),
    ];
    let amend = |number| Origin::Amend(Some(id(number)));
    let all = vec![
        made(6, 60, amend(5)),
        made(5, 50, amend(4)),
        made(3, 40, Origin::Amend(None)),
        made(3, 40, Origin::New),
        made(2, 30, Origin::Amend(None)),
    ];
    assert_eq!(read(&lines, Bound::All, MANY).made, all);
    assert_eq!(read(&lines, from(60), MANY).made, all[..1]);
    assert_eq!(read(&lines, from(61), MANY).made, []);
}

// REQ-CAPTURE-007: the second of the bound counts. The clock can have been set back, so an older entry does not end the reading.
#[test]
fn every_entry_is_judged_by_its_own_time() {
    let lines = [
        line(5, 100, "commit: e"),
        line(4, 99, "commit: d"),
        line(3, 101, "revert: c"),
        line(2, 200, "checkout: moving from a to b"),
        line(1, 100, "cherry-pick: a"),
    ];
    let found = read(&lines, from(100), MANY);
    let commits: Vec<CommitId> = found.made.into_iter().map(|one| one.commit).collect();
    assert_eq!(commits, [id(5), id(3), id(1)]);
}

// REQ-CAPTURE-007: as many entries as were asked for can be all or not. Only the entry of a commit that was made here has the time of
// the entry: one of a checkout has that of a commit that can be years old.
#[test]
fn a_list_that_does_not_reach_the_bound_is_cut() {
    let commit = |at| line(1, at, "commit: x");
    let checkout = |at| line(2, at, "checkout: moving from a to b");
    for (what, lines, bound, asked, expected) in [
        ("shorter", vec![commit(50)], from(10), 2, false),
        ("shorter, all", vec![commit(50)], Bound::All, 2, false),
        ("nothing", vec![], from(10), 2, false),
        (
            "full, all",
            vec![commit(50), commit(1)],
            Bound::All,
            2,
            true,
        ),
        (
            "full, to the bound",
            vec![commit(50), commit(10)],
            from(10),
            2,
            true,
        ),
        (
            "full, beyond it",
            vec![commit(50), commit(9)],
            from(10),
            2,
            false,
        ),
        (
            "the last is none",
            vec![commit(50), checkout(1)],
            from(10),
            2,
            true,
        ),
        (
            "one before it is",
            vec![commit(9), checkout(50)],
            from(10),
            2,
            false,
        ),
        (
            "no commit at all",
            vec![checkout(1), checkout(1)],
            from(10),
            2,
            true,
        ),
        (
            "no entry",
            vec!["x\n".into(), "y\n".into()],
            from(10),
            2,
            true,
        ),
        (
            "set back once",
            vec![commit(9), commit(50)],
            from(10),
            2,
            true,
        ),
    ] {
        assert_eq!(read(&lines, bound, asked).is_cut, expected, "{what}");
    }
}

// REQ-CAPTURE-007, REQ-NFR-008: both object formats, and lines that Git does not print. One that names no commit still stands between
// the entries around it, so an amend after it replaced nobody knows what.
#[test]
fn a_line_that_is_no_entry_says_nothing() {
    let long = "e".repeat(64);
    let hash = id(7);
    let hash = hash.as_str();
    for wrong in [
        "no entry\n".to_string(),
        " \n".to_string(),
        format!("{} 5 commit: x\n", &hash[1..]),
        format!("{} 5 commit: x\n", hash.replace('7', "G")),
    ] {
        let lines = [
            line(9, 9, "commit (amend): x"),
            wrong,
            format!("{long} 8 commit: x"),
        ];
        let of_long = Made {
            commit: CommitId::new(&long).unwrap(),
            ..made(1, 8, Origin::New)
        };
        let expected = [made(9, 9, Origin::Amend(None)), of_long];
        assert_eq!(read(&lines, Bound::All, MANY).made, expected);
    }
    // It names its commit, and says nothing of the time of the entry.
    for time in [
        "",
        "+5",
        "-5",
        "x",
        "5x",
        "100000000000",
        "99999999999999999999",
    ] {
        let lines = [
            line(9, 9, "commit (amend): x"),
            format!("{hash} {time} commit: x\n"),
        ];
        let expected = [made(9, 9, Origin::Amend(Some(id(7))))];
        assert_eq!(read(&lines, Bound::All, MANY).made, expected, "{time}");
    }
    assert_eq!(read(&[], Bound::All, MANY), Reflog::default());
    // What it keeps can be printed: nothing of a message is in it.
    let secret = read(&[line(1, 1, "commit: hunter2")], Bound::All, MANY);
    assert!(!format!("{secret:?}").contains("hunter2"));
}

// REQ-CAPTURE-007, REQ-NFR-008: a second reader, which goes over the entries as they were made, finds the same; a list that is damaged
// is read without a panic.
#[test]
fn a_second_reader_finds_the_same() {
    #[derive(Debug)]
    struct Case {
        /// The commit, the time and the message, newest first.
        entries: Vec<(usize, u64, &'static str)>,
        bound: Option<u64>,
        asked: usize,
        damage: (usize, u8),
    }
    let messages = [
        "commit: a",
        "commit (amend): a",
        "commit (merge): a",
        "cherry-pick: a",
        "cherry-pick: fast-forward",
        "revert: a",
        "checkout: a",
        "rebase (pick): a",
    ];
    let generate = |rng: &mut Rng, size: usize| {
        let entry = |rng: &mut Rng| (rng.below(6), rng.below(20) as u64, *rng.pick(&messages));
        Case {
            entries: (0..rng.below(size + 1)).map(|_| entry(rng)).collect(),
            bound: (rng.below(4) > 0).then(|| rng.below(22) as u64),
            asked: size,
            damage: (rng.below(4000), (rng.next() >> 9) as u8),
        }
    };
    check(5000, 24, generate, |case| {
        let lines = case.entries.iter();
        let lines: Vec<String> = lines.map(|(c, at, m)| line(*c, *at, m)).collect();
        let bound = case.bound.map_or(Bound::All, from);
        let found = read(&lines, bound, case.asked);

        let mut expected = Vec::new();
        let mut reached = false;
        for (index, (commit, at, message)) in case.entries.iter().enumerate().rev() {
            if ["checkout: a", "rebase (pick): a", messages[4]].contains(message) {
                continue;
            }
            let is_before = case.bound.is_some_and(|bound| *at < bound);
            let is_first = !case.entries[index + 1..].iter().any(|(_, _, message)| {
                !["checkout: a", "rebase (pick): a", messages[4]].contains(message)
            });
            reached |= is_first && is_before;
            if is_before {
                continue;
            }
            let older = case.entries.get(index + 1).map(|(older, _, _)| *older);
            let origin = match *message == messages[1] {
                true => Origin::Amend(older.filter(|older| older != commit).map(id)),
                false => Origin::New,
            };
            expected.insert(0, made(*commit, *at, origin));
        }
        let is_cut = case.entries.len() == case.asked && !reached;

        let mut damaged = lines.concat().into_bytes();
        if let Some(byte) = damaged.get_mut(case.damage.0) {
            *byte = case.damage.1;
        }
        let of_damaged = Reflog::parse(&damaged, bound, case.asked);
        let within = |one: &Made| bound.takes(one.at);
        found.made == expected && found.is_cut == is_cut && of_damaged.made.iter().all(within)
    });
}
