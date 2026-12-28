//! What a purge leaves to do on remotes: the state file `purging`, the remotes that are visited, what is sent to one and how
//! it ends there (ARCHITECTURE section 5.6, FORMATS sections 6 and 8).

use register_core::event::{EventName, RemoteName};
use register_core::ids::CommitId;
use register_core::ledger::Ledger;
use register_core::record::Record;
use register_core::sync::purge::{
    Ending, Kind, Purging, Unfinished, Waiting, brings, deletes_content, knows, purged_at,
    selection, unburied, waiting,
};
use register_core::sync::{FileError, Parsed, after};

use crate::support::Rng;
use crate::world::*;

fn name(text: &str) -> RemoteName {
    RemoteName::new(text).unwrap()
}

fn stamp(number: u32) -> EventName {
    EventName::new(6, 7, number).unwrap()
}

/// The stamp of most entries here, as it is in the file.
const NOTED: &str = r#""noted":"00000000000000000006-0000000007-000001""#;

/// A remote that waits, with the digit of the commit of its ref.
fn one(remote: &str, commit_of: Option<char>, last: Option<Unfinished>) -> Waiting {
    Waiting {
        last,
        ..Waiting::new(&name(remote), commit_of.map(commit), stamp(1))
    }
}

/// What a purge writes about the session of the tests at the start.
fn begun(at: u64, remotes: Vec<Waiting>) -> Purging {
    Purging::purge(&key(ROOT), time(at), remotes, None)
}

/// The same when the removal in the clone is finished.
fn at_remotes(at: u64, remotes: Vec<Waiting>) -> Purging {
    let mut purging = begun(at, remotes);
    purging.finish_here();
    purging
}

fn text(purging: &Purging) -> String {
    String::from_utf8(purging.encode().unwrap().unwrap()).unwrap()
}

fn parsed(text: &str) -> Purging {
    match Purging::parse(text.as_bytes()) {
        Ok(Parsed::Known(purging)) => purging,
        other => panic!("{other:?}"),
    }
}

const WORDS: [(Unfinished, &str); 5] = [
    (Unfinished::Refused, "refused"),
    (Unfinished::Unreachable, "unreachable"),
    (Unfinished::KeptMoving, "kept moving"),
    (Unfinished::NotSigned, "not signed"),
    (Unfinished::Unfit, "unfit"),
];

// REQ-PRIV-002: FORMATS section 6, `purging`.
#[test]
fn what_waits_is_written_and_read_back() {
    let a = "a".repeat(40);
    let b = "b".repeat(64);
    let remotes = vec![one("up", Some('b'), None), one("origin", Some('a'), None)];
    let purging = at_remotes(5, remotes);
    let expected = format!(
        r#"{{"at":5,"kind":"purge","remotes":[{{{NOTED},"ref":"{a}","remote":"origin"}},{{{NOTED},"ref":"{b}","remote":"up"}}],"session":"{ROOT}","t":"purging","v":1}}"#
    );
    assert_eq!(text(&purging), expected);
    assert_eq!(parsed(&expected), purging);
    assert_eq!((purging.at(), purging.kind()), (time(5), Kind::Purge));
    assert_eq!(purging.session(), Some(&key(ROOT)));
    assert_eq!(
        purging.at_remote(&name("up")),
        Some(&one("up", Some('b'), None))
    );
    assert_eq!(purging.at_remote(&name("other")), None);

    for (last, word) in WORDS {
        assert_eq!(last.as_str(), word);
        let purging = at_remotes(5, vec![one("o", None, Some(last))]);
        let expected = format!(
            r#"{{"at":5,"kind":"purge","remotes":[{{"last":"{word}",{NOTED},"remote":"o"}}],"session":"{ROOT}","t":"purging","v":1}}"#
        );
        assert_eq!(text(&purging), expected);
        assert_eq!(parsed(&expected), purging);
    }
}

// REQ-PRIV-003: this version reads what waits of a scrub, and does not lose what it says.
#[test]
fn what_waits_of_a_scrub_is_read() {
    let (one, two) = ("1".repeat(64), "2".repeat(64));
    let held = |held: &str| {
        format!(
            r#"{{"at":5,"held":[{held}],"kind":"scrub","remotes":[{{"remote":"o"}}],"t":"purging","v":1}}"#
        )
    };
    let file = held(&format!(r#""{one}","{two}""#));
    assert_eq!(parsed(&file).kind(), Kind::Scrub);
    assert_eq!(text(&parsed(&file)), file);
    let without =
        r#"{"at":5,"kind":"scrub","remotes":[{"remote":"o"}],"t":"purging","v":1}"#.to_string();
    assert_eq!(text(&parsed(&without)), without);
    let wrong = [
        (held(""), FileError::NotExact),
        (held(&format!(r#""{two}","{one}""#)), FileError::NotExact),
        (held(&format!(r#""{one}","{one}""#)), FileError::NotExact),
        (held(r#""abc""#), FileError::BadField("held")),
        (
            held(&format!(r#""{one}""#)).replace("scrub", "purge"),
            FileError::NotExact,
        ),
    ];
    for (file, error) in wrong {
        assert_eq!(Purging::parse(file.as_bytes()), Err(error), "{file}");
    }
}

// REQ-PRIV-002, REQ-NFR-007: a file that is damaged is told from one of a newer version, and neither is taken for one that
// says nothing.
#[test]
fn a_file_that_is_wrong_is_refused() {
    let bad = |key| Err(FileError::BadField(key));
    let with = |remotes: &str| {
        format!(
            r#"{{"at":5,"kind":"purge","remotes":[{remotes}],"session":"{ROOT}","t":"purging","v":1}}"#
        )
    };
    let rows = [
        (
            with(r#"{"remote":"b"},{"remote":"a"}"#),
            Err(FileError::NotExact),
        ),
        (
            with(r#"{"remote":"a"},{"remote":"a"}"#),
            Err(FileError::NotExact),
        ),
        (with(r#"{"more":1,"remote":"a"}"#), Err(FileError::NotExact)),
        // Without `here` the file goes with its last remote.
        (with(""), bad("remotes")),
        (with(r#"{}"#), bad("remotes")),
        (with(r#"{"remote":"-a"}"#), bad("remotes")),
        (with(r#"{"ref":"abc","remote":"a"}"#), bad("remotes")),
        (with(r#"{"last":"done","remote":"a"}"#), bad("remotes")),
        (with(r#"{"last":1,"remote":"a"}"#), bad("remotes")),
        (with(r#"{"noted":1,"remote":"a"}"#), bad("remotes")),
        (with(r#"{"noted":"6-7-1","remote":"a"}"#), bad("remotes")),
        (with(r#"{"isOrdered":1,"remote":"a"}"#), bad("remotes")),
        // It is left out when it is not so.
        (with(r#"{"isOrdered":false,"remote":"a"}"#), bad("remotes")),
        (
            with(r#"{"remote":"a"}"#).replace(ROOT, "nobody"),
            bad("session"),
        ),
        (with("7"), bad("remotes")),
        (
            with(r#"{"remote":"a"}"#).replace(r#""purge""#, r#""odd""#),
            bad("kind"),
        ),
        (
            with(r#"{"remote":"a"}"#).replace(r#""at":5,"#, ""),
            bad("at"),
        ),
        (
            with(r#"{"remote":"a"}"#).replace(r#""remotes""#, r#""more":1,"remotes""#),
            Err(FileError::NotExact),
        ),
        (
            with(r#"{"remote":"a"}"#).replace(r#""v":1"#, r#""v":2"#),
            Ok(Parsed::Newer),
        ),
        (
            r#"{"at":5,"kind":"purge","t":"purging","v":1}"#.into(),
            bad("remotes"),
        ),
        (r#"{"t":"trusted","v":1}"#.into(), Ok(Parsed::Newer)),
    ];
    for (file, expected) in rows {
        assert_eq!(Purging::parse(file.as_bytes()), expected, "{file}");
    }
    for bytes in [&b""[..], b"\xff", b"{} "] {
        let read = Purging::parse(bytes);
        assert!(matches!(read, Err(FileError::NotCanonical(_))));
    }
}

// REQ-PRIV-002: a remote leaves the file when it is done, and the file goes with the last one.
#[test]
fn a_remote_leaves_when_it_is_done() {
    let remotes = || vec![one("a", Some('a'), None), one("b", None, None)];
    let mut purging = at_remotes(5, remotes());
    purging.end(&name("a"), Ending::Not(Unfinished::Refused));
    let expected = [
        one("a", Some('a'), Some(Unfinished::Refused)),
        one("b", None, None),
    ];
    assert_eq!(purging.remotes(), expected);
    // The next try ends in another way.
    purging.end(&name("a"), Ending::Not(Unfinished::Unreachable));
    assert_eq!(purging.remotes()[0].last, Some(Unfinished::Unreachable));
    // One that is not in the file does not get into it.
    purging.end(&name("c"), Ending::Not(Unfinished::Refused));
    purging.end(&name("c"), Ending::Done);
    assert_eq!(purging.remotes().len(), 2);

    purging.end(&name("a"), Ending::Done);
    assert_eq!(purging.remotes(), [one("b", None, None)]);
    assert!(purging.encode().unwrap().is_some());
    purging.end(&name("b"), Ending::NothingThere);
    assert_eq!(purging.remotes(), []);
    assert_eq!(purging.encode(), Ok(None));
}

// REQ-PRIV-002: a purge that is run again keeps the remotes that waited, although the store has forgotten their refs by then.
#[test]
fn a_purge_that_is_run_again_keeps_what_waited() {
    let refused = Some(Unfinished::Refused);
    let first = vec![one("b", Some('a'), refused), one("d", Some('a'), refused)];
    let first = at_remotes(5, first);
    let now = vec![
        one("d", Some('b'), None),
        one("a", None, None),
        one("b", None, None),
    ];
    let again = Purging::purge(&key(ROOT), time(9), now, Some(first));
    let expected = [
        one("a", None, None),
        one("b", Some('a'), refused),
        one("d", Some('b'), refused),
    ];
    // The tombstone has the time of the first run, so both write the same record. The removal here is done again.
    assert_eq!((again.at(), again.remotes()), (time(5), &expected[..]));
    assert!(again.is_open_here());

    // A purge takes the place of a scrub that waited: nothing of the session is kept any more. Its tombstone is another one.
    let id = "1".repeat(64);
    let scrub = parsed(&format!(
        r#"{{"at":5,"held":["{id}"],"kind":"scrub","remotes":[{{"remote":"o"}}],"session":"{ROOT}","t":"purging","v":1}}"#
    ));
    let purging = Purging::purge(&key(ROOT), time(9), vec![], Some(scrub));
    assert_eq!(
        text(&purging),
        format!(
            r#"{{"at":9,"here":true,"kind":"purge","remotes":[{{"remote":"o"}}],"session":"{ROOT}","t":"purging","v":1}}"#
        )
    );
    assert_eq!(at_remotes(9, vec![]).encode(), Ok(None));
}

// REQ-PRIV-002: a person who runs `purge` orders the deletion at every remote of the file, and it stays ordered. What a
// tombstone brought is not ordered. A file without a remote is always one of a command.
#[test]
fn a_deletion_is_ordered_for_each_remote() {
    let mut arrived = begun(5, vec![one("a", None, None), one("b", None, None)]);
    assert!(!arrived.is_ordered(true));
    assert!(!text(&arrived).contains("isOrdered"));
    arrived.order();
    let file = format!(
        r#"{{"at":5,"here":true,"kind":"purge","remotes":[{{"isOrdered":true,{NOTED},"remote":"a"}},{{"isOrdered":true,{NOTED},"remote":"b"}}],"session":"{ROOT}","t":"purging","v":1}}"#
    );
    assert_eq!(text(&arrived), file);
    assert_eq!(parsed(&file), arrived);

    arrived.add([one("b", Some('b'), None), one("c", None, None)]);
    let all = arrived.remotes().iter();
    let all: Vec<_> = all
        .map(|one| (one.remote.as_str(), one.is_ordered))
        .collect();
    assert_eq!(all, [("a", true), ("b", true), ("c", false)]);
    assert_eq!(arrived.remotes()[1].commit, Some(commit('b')));
    // One that is ordered says that a person ran the command here.
    assert!(arrived.is_ordered(true));
    let empty = begun(5, vec![]);
    assert!(empty.is_ordered(false) && !empty.is_ordered(true));
}

// REQ-PRIV-002: a remote may hold something when any record of its ledger names the session, or it had a ref of it, or its
// ledger cannot be read.
#[test]
fn a_remote_that_may_hold_something_is_visited() {
    let session = &key(ROOT);
    let visit = |ledger: Option<&Ledger>, of: Option<CommitId>| {
        let waiting = waiting(session, &name("o"), ledger, of, stamp(4))?;
        assert_eq!(waiting.noted, Some(stamp(4)));
        Some(waiting.commit)
    };
    let nothing = Ledger::new();
    assert_eq!(visit(Some(&nothing), None), None);
    assert_eq!(
        visit(Some(&nothing), Some(commit('a'))),
        Some(Some(commit('a')))
    );
    assert_eq!(visit(None, None), Some(None));

    let others = ledger([
        &entry(OTHER, 1),
        &link('a', SUB),
        &void('a', DEEP),
        &purge(OTHER),
    ]);
    assert_eq!(visit(Some(&others), None), None);
    assert!(!knows(session, &others));
    let naming = [
        entry(ROOT, 1),
        link('a', ROOT),
        void('a', ROOT),
        purge(ROOT),
        scrub(ROOT, 3),
    ];
    for record in &naming {
        let ledger = others.merge(&ledger([record])).unwrap();
        assert!(knows(session, &ledger));
        assert_eq!(visit(Some(&ledger), None), Some(None), "{}", record.path());
    }
    let newer = with_newer(&others, [&newer_entry(ROOT)]);
    assert_eq!(visit(Some(&newer), None), Some(None));
}

// REQ-PRIV-002, REQ-SYNC-002: a remote gets the tombstones of the session and no other record, whatever else waits.
#[test]
fn only_the_tombstones_of_the_session_are_sent() {
    let (whole, part) = (purge(ROOT), scrub(ROOT, 1));
    let others = [
        entry(ROOT, 1),
        link('a', ROOT),
        void('b', ROOT),
        purge(OTHER),
        entry(OTHER, 2),
        purge(SUB),
    ];
    let local = ledger(others.iter().chain([&whole, &part]));
    let local = with_newer(&local, [&newer_tombstone(ROOT)]);
    let sent = |remote: &Ledger| {
        let selection = selection(&key(ROOT), &local, remote);
        assert_eq!((selection.snapshots.len(), selection.held.len()), (0, 0));
        let paths = selection.records.iter();
        let paths: Vec<String> = paths.map(|path| path.as_str().to_string()).collect();
        (paths, after(remote, &local, &selection).unwrap())
    };
    let paths = |records: &[&Record]| {
        let mut paths: Vec<String> = records.iter().map(|one| one.path().to_string()).collect();
        paths.sort();
        paths
    };
    // Also a remote that has only a ref of it gets them.
    let (records, next) = sent(&Ledger::new());
    assert_eq!(records, paths(&[&whole, &part]));
    assert!(next.session(&key(ROOT)).unwrap().purged());
    assert_eq!(next.len(), 2);

    let remote = ledger([&entry(ROOT, 1), &part, &entry(OTHER, 7)]);
    let (records, next) = sent(&remote);
    assert_eq!(records, paths(&[&whole]));
    assert_eq!(next, remote.merge(&ledger([&whole])).unwrap());

    assert_eq!(sent(&local).0, [""; 0]);
}

// REQ-PRIV-002: tombstones that could not be signed do not keep the content there (DECISIONS D57). Any other reason does,
// because the ref goes after them.
#[test]
fn the_content_goes_after_the_tombstones() {
    assert!(deletes_content(Ok(())));
    for (reason, word) in WORDS {
        let is_unsigned = reason == Unfinished::NotSigned;
        assert_eq!(deletes_content(Err(reason)), is_unsigned, "{word}");
        assert_eq!(Ending::Not(reason).as_str(), word);
        assert!(!Ending::Not(reason).is_over());
    }
    for (ending, word) in [
        (Ending::GivenUp, "given up"),
        (Ending::Done, "done"),
        (Ending::NothingThere, "nothing there"),
    ] {
        assert!(ending.is_over());
        assert_eq!(ending.as_str(), word);
    }
}

// REQ-PRIV-002: that the removal here is not finished is in the file from the start, also when no remote waits. The file goes
// when neither is left (FORMATS section 6).
#[test]
fn what_is_left_in_this_clone_is_written_and_read_back() {
    let file = |here: &str, remotes: &str| {
        format!(
            r#"{{"at":5,"here":{here},"kind":"purge","remotes":[{remotes}],"session":"{ROOT}","t":"purging","v":1}}"#
        )
    };
    let mut purging = begun(5, vec![one("o", None, None)]);
    assert!(purging.is_open_here());
    assert_eq!(
        text(&purging),
        file("true", &format!(r#"{{{NOTED},"remote":"o"}}"#))
    );
    assert_eq!(parsed(&text(&purging)), purging);
    purging.end(&name("o"), Ending::Done);
    assert_eq!(text(&purging), file("true", ""));
    assert_eq!(parsed(&text(&purging)), purging);
    purging.finish_here();
    assert_eq!(purging.encode(), Ok(None));

    let scrub = file("true", r#"{"remote":"o"}"#).replace(r#""purge""#, r#""scrub""#);
    assert_eq!(text(&parsed(&scrub)), scrub);
    for here in ["false", "1", &format!(r#"["{}"]"#, "a".repeat(40))] {
        let file = file(here, r#"{"remote":"o"}"#);
        let error = Err(FileError::BadField("here"));
        assert_eq!(Purging::parse(file.as_bytes()), error, "{file}");
    }
}

// REQ-PRIV-002: a file of the form before this one has no session and a list of commits. Its tombstone was written before it, so
// the ledger names the session, and the list says that the removal is not finished.
#[test]
fn a_file_with_a_list_of_commits_is_read() {
    let id = "a".repeat(40);
    let file = |here: &str| {
        format!(
            r#"{{"at":5,{here}"kind":"purge","remotes":[{{"remote":"o"}}],"t":"purging","v":1}}"#
        )
    };
    let mut open = parsed(&file(&format!(r#""here":["{id}"],"#)));
    assert_eq!((open.session(), open.is_open_here()), (None, true));
    open.name(&key(ROOT));
    let without = Waiting {
        noted: None,
        ..one("o", None, None)
    };
    assert_eq!(open, begun(5, vec![without]));
    // One that is named already keeps its name.
    open.name(&key(OTHER));
    assert_eq!(open.session(), Some(&key(ROOT)));
    assert!(!parsed(&file("")).is_open_here());
    for here in ["[]", r#"["abc"]"#, "[1]", "true", "1"] {
        let file = file(&format!(r#""here":{here},"#));
        let error = Err(FileError::BadField("here"));
        assert_eq!(Purging::parse(file.as_bytes()), error, "{file}");
    }
}

// REQ-PRIV-002: a commit that a `sync` sent after the purge began is in the entry, with a new stamp. It is ordered when the others
// are, and what is known of the last try stays.
#[test]
fn what_was_sent_late_changes_the_entry() {
    let unreachable = Some(Unfinished::Unreachable);
    let old = Waiting {
        noted: None,
        ..one("a", Some('b'), None)
    };
    let cases = [
        (None, None),
        (Some(one("a", None, unreachable)), unreachable),
        (Some(one("a", Some('c'), None)), None),
        (Some(one("a", Some('b'), None)), None),
        (Some(old), None),
    ];
    for (before, last) in cases {
        for is_ordered in [false, true] {
            let mut purging = at_remotes(5, before.iter().cloned().collect());
            purging.add([one("z", None, None)]);
            if is_ordered {
                purging.order();
            }
            purging.sent(&name("a"), commit('b'), stamp(2));
            let expected = Waiting {
                is_ordered,
                noted: Some(stamp(2)),
                ..one("a", Some('b'), last)
            };
            assert_eq!(purging.at_remote(&name("a")), Some(&expected));
            assert!(!purging.is_open_here());
            assert_eq!(parsed(&text(&purging)), purging);
        }
    }
}

// REQ-PRIV-002: whatever a purge and the senders of its clone do with the file, no entry is ever one that it was before:
// a stamp that an entry lost never comes back, and only what puts a remote in or notes a push changes one.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn no_entry_is_one_that_it_was_before() {
    let mut touched = 0;
    for seed in 0..400 {
        let mut rng = Rng::new(seed);
        let mut purging = begun(5, vec![]);
        let mut earlier: Vec<(String, Option<EventName>)> = Vec::new();
        for number in 0..30 {
            let before: Vec<Waiting> = purging.remotes().to_vec();
            let remote = *rng.pick(&["a", "b", "c"]);
            // Few of them, as a session has few commits.
            let of = *rng.pick(&['a', 'b']);
            let what = rng.below(5);
            match what {
                0 => purging.sent(&name(remote), commit(of), stamp(number)),
                1 => {
                    let of = (rng.below(2) == 0).then(|| commit(of));
                    purging.add([Waiting::new(&name(remote), of, stamp(number))]);
                }
                2 => purging.end(&name(remote), Ending::Done),
                3 => {
                    let why = *rng.pick(&[Unfinished::KeptMoving, Unfinished::Refused]);
                    purging.end(&name(remote), Ending::Not(why));
                }
                _ => purging = parsed(&text(&purging)),
            }
            for old in &before {
                let now = purging.at_remote(&old.remote).map(|now| now.noted);
                let is_touched = old.remote == name(remote) && what < 3;
                assert_eq!(now != Some(old.noted), is_touched, "{seed}: {what} {old:?}");
                if is_touched {
                    earlier.push((old.remote.as_str().to_string(), old.noted));
                }
            }
            for now in purging.remotes() {
                let now = (now.remote.as_str().to_string(), now.noted);
                assert!(!earlier.contains(&now), "{seed}: {now:?}");
            }
        }
        touched += earlier.len();
    }
    assert!(touched > 1000, "{touched}");
}

// REQ-PRIV-002: a remote that got records of a purged session and no tombstone is known by its ledger. Any record that names the
// session counts, and a tombstone of a snapshot is none of the session.
#[test]
fn a_remote_that_was_not_told_is_found() {
    let (root, other, deep) = (key(ROOT), key(OTHER), key(DEEP));
    let purged = std::collections::BTreeSet::from([&root, &other]);
    let found = |records: &[&Record]| {
        let found = unburied(&purged, &ledger(records.iter().copied()));
        let found = found
            .into_iter()
            .map(|session| session.as_str().to_string());
        found.collect::<Vec<_>>()
    };
    assert_eq!(found(&[]), [""; 0]);
    assert_eq!(found(&[&entry(DEEP, 1), &purge(OTHER)]), [""; 0]);
    let naming = [
        entry(ROOT, 1),
        link('a', ROOT),
        void('a', ROOT),
        scrub(ROOT, 3),
    ];
    for record in &naming {
        assert_eq!(found(&[record, &purge(OTHER)]), [ROOT]);
        assert_eq!(found(&[record, &purge(ROOT), &purge(OTHER)]), [""; 0]);
    }
    let mut both = [ROOT.to_string(), OTHER.to_string()];
    both.sort();
    let mut found = found(&[&entry(ROOT, 1), &link('a', OTHER)]);
    found.sort();
    assert_eq!(found, both);

    let (first, second) = (entry(ROOT, 1), link('a', ROOT));
    let theirs = ledger([&first, &second, &entry(OTHER, 1)]);
    assert!(brings(&root, &theirs, None));
    assert!(brings(&root, &theirs, Some(&Ledger::new())));
    assert!(brings(&root, &theirs, Some(&ledger([&first]))));
    assert!(!brings(&root, &theirs, Some(&ledger([&first, &second]))));
    assert!(!brings(&deep, &theirs, Some(&Ledger::new())));
}

// REQ-PRIV-002: every clone takes the same time from the ledger, whichever tombstones arrived. One of a snapshot is none.
#[test]
fn the_time_of_the_tombstone_is_the_earliest() {
    let session = &key(ROOT);
    let none = ledger([&entry(ROOT, 1), &scrub(ROOT, 1), &purge(OTHER)]);
    assert_eq!(purged_at(session, &none), None);
    let of = |at: u64| {
        let tombstone = register_core::record::Tombstone::new(session.clone(), None, time(at));
        Record::new(register_core::record::Body::Tombstone(tombstone)).unwrap()
    };
    let all = none.merge(&ledger([&of(9), &of(7), &of(8)])).unwrap();
    assert_eq!(purged_at(session, &all), Some(time(7)));
}

// REQ-PRIV-002: a remote that is given up leaves the file, and the others stay.
#[test]
fn a_remote_that_is_given_up_leaves() {
    let remotes = vec![one("a", Some('a'), None), one("b", None, None)];
    let mut purging = begun(5, remotes);
    purging.end(&name("a"), Ending::GivenUp);
    assert_eq!(purging.remotes(), [one("b", None, None)]);
}
