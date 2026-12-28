//! Refs with names that are not the register's, which anybody can make who has access to the store (ARCHITECTURE section
//! 7.2). They cannot stop a write, a clean-up or a count.

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use register_host::{
    Applied, HostError, Leftover, Limits, Locked, Output, Store, StoreError, Tidied,
};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::make::{adding, link, redacted, session, snapshot};
use crate::reader::{Noted, gits};
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host, moves, plant};

/// Names that no Rust string can hold, where temporary refs are and where those of sessions are.
const STRANGE: [&[u8]; 4] = [
    b"refs/register/tmp/a\xff",
    b"refs/register/tmp/1766430000000000000-2-3/\xff",
    b"refs/register/sessions/ab/codex_1\xff",
    b"refs/register/sessions/\xff\xfe",
];

/// The names of all refs, as Git prints them.
fn listed(store: &str) -> Vec<Vec<u8>> {
    let args = ["for-each-ref", "--format=%(refname)"];
    let git = Command::new("git")
        .envs([crate::support::ceiling()])
        .args(args)
        .current_dir(store)
        .output();
    let printed = git.unwrap().stdout;
    let lines = printed.split(|byte| *byte == b'\n');
    lines
        .filter(|line| !line.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

// REQ-STORE-007, REQ-NFR-008, REQ-QUERY-009
#[test]
fn a_ref_with_a_name_that_is_not_text_stops_nothing() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let (of, text) = (session(1), redacted("text"));
        let mut plan = adding(None, vec![link(1, 1, 0)]);
        plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
            .unwrap();
        let first = moves(fixture.apply(&plan));
        let id = first.ledger.clone().unwrap();
        for name in STRANGE {
            plant::point_packed(&store, name, id.as_str());
        }
        let temporary = "refs/register/tmp/1766430000000000000-2-3/ledger";
        plant::point(&store, temporary, id.as_str());

        // A look, with what stays counted for itself.
        let found = fixture.store().leftovers(Locked::Held).unwrap();
        assert_eq!(found.of(Leftover::TemporaryRef), 1);
        assert_eq!(found.of(Leftover::StrangeRef), 2);
        // Tidying up takes what this version made, and says what it did not.
        for removed in [1, 0] {
            let tidied = fixture.store().tidy(Locked::Held).unwrap();
            assert_eq!(tidied.removed.of(Leftover::TemporaryRef), removed);
            assert_eq!(tidied.removed.of(Leftover::StrangeRef), 0);
            assert_eq!((tidied.strange_refs, tidied.problem), (2, None));
        }
        // Writes of both kinds, with the lock and without locks.
        let plan = adding(first.ledger, vec![link(2, 1, 0)]);
        let second = moves(fixture.apply(&plan)).ledger;
        let mut plan = adding(second, vec![link(3, 1, 0)]);
        let old = first.sessions[of.id()].clone();
        plan.replace_session(&of, old, vec![snapshot(&of, 2, &text)])
            .unwrap();
        let third = moves(fixture.store().apply(&plan, Locked::Unsupported));
        let new = third.sessions[of.id()].clone().unwrap();
        // The sessions, for `status`.
        let sessions = BTreeMap::from([(of.id().clone(), new)]);
        assert_eq!(fixture.store().session_refs(), Ok(sessions));

        let of = session_ref(of.id().as_str()).unwrap();
        let mut expected: Vec<Vec<u8>> = STRANGE.map(<[u8]>::to_vec).to_vec();
        expected.extend([LEDGER_REF.into(), of.into_bytes()]);
        expected.sort();
        assert_eq!(listed(&store), expected);
    }
}

/// Every ref with its object ID, and the ref that it stands for if it is a symbolic one.
fn all_refs(store: &str) -> String {
    let format = "--format=%(refname) %(objectname) %(symref)";
    plant::git_with(store, &["for-each-ref", format], b"")
}

// REQ-STORE-007, REQ-NFR-008: a ref among the temporary ones that this version would not have made can be that of a newer
// one, and what it leads to is there because of it alone. Each is counted alone, and everybody leaves it at any age, with the
// word of a person too (DECISIONS D101).
// model: Store.ARefOfOthersIsLeftToThem
#[test]
fn a_temporary_ref_of_another_shape_stays() {
    let id = "a".repeat(64);
    let names = [
        "refs/register/tmp/other".to_string(),
        "refs/register/tmp/other/ledger".to_string(),
        "refs/register/tmp/1-2-3".to_string(),
        "refs/register/tmp/1-2-3/ledger/x".to_string(),
        "refs/register/tmp/01-2-3/ledger".to_string(),
        format!("refs/register/tmp/1-2-3-4/{id}"),
        "refs/register/tmp/\u{fe}\u{1f600}\"'".to_string(),
    ];
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
        let first = first.ledger.unwrap();
        let mut number = 1;
        // Loose, packed, and standing for the ledger, which stays.
        for how in ["loose", "packed", "symbolic"] {
            for name in &names {
                let clean = all_refs(&store);
                match how {
                    "loose" => plant::point(&store, name, first.as_str()),
                    "packed" => plant::point_packed(&store, name.as_bytes(), first.as_str()),
                    _ => drop(fixture.git(&["symbolic-ref", name, LEDGER_REF])),
                }
                let planted = all_refs(&store);
                assert_ne!(planted, clean);
                for lock in [Locked::Held, Locked::Unsupported] {
                    let found = fixture.store().leftovers(lock).unwrap();
                    assert_eq!(found.of(Leftover::StrangeRef), 1, "{how} {name}");
                    assert_eq!(found.of(Leftover::TemporaryRef), 0, "{how} {name}");
                    let expected = Tidied {
                        strange_refs: 1,
                        ..Tidied::default()
                    };
                    assert_eq!(fixture.store().tidy(lock), Ok(expected), "{how} {name}");
                }
                let expected = Tidied {
                    strange_refs: 1,
                    ..Tidied::default()
                };
                let tidied = fixture.store().tidy_undisturbed();
                assert_eq!(tidied, Ok(expected), "{how} {name}");
                assert_eq!(all_refs(&store), planted, "{how} {name}");
                fixture.git(&["update-ref", "--no-deref", "-d", name]);
                assert_eq!(all_refs(&store), clean, "{how} {name}");
            }
            // Writers pass by.
            plant::point(&store, &names[0], first.as_str());
            for lock in [Locked::Held, Locked::Unsupported] {
                number += 1;
                let plan = adding(fixture.head(), vec![link(number, 1, 0)]);
                let applied = match lock {
                    Locked::Held => fixture.apply(&plan),
                    _ => fixture.store().apply(&plan, lock),
                };
                assert!(moves(applied).ledger.is_some());
                assert!(fixture.refs().contains(&names[0]));
            }
            fixture.git(&["update-ref", "--no-deref", "-d", &names[0]]);
        }
    }
}

// REQ-STORE-007, DECISIONS D101: a crash of the machine can leave one of our own temporary refs with nothing in it, or with other bytes.
// Git does not delete it, and no `git gc` gets through beside it. It goes as a file, by the rules for one that holds an ID.
// model: Store.NothingTemporaryStays
#[test]
fn a_temporary_ref_of_ours_without_an_id_goes() {
    const HOUR: u64 = 3_600_000_000_000;
    const LEFT: u64 = 1_766_430_000_000_000_000;
    let session = session_ref(session(1).id().as_str()).unwrap();
    let id = session.rsplit_once('/').unwrap().1;
    for git in gits() {
        for content in ["", "\0\0\0", "garbage\n"] {
            for below in ["ledger", id] {
                let site = Noted::new("sha1", &git);
                let layout = &site.fixture.layout;
                let store = layout.store();
                let mut watched = Watched::new(site.host());
                moves(watched.apply(layout, &adding(None, vec![link(1, 1, 0)]), Locked::Held));
                let name = format!("refs/register/tmp/{LEFT}-2-3/{below}");
                let file = format!("{store}/{name}");
                let of_others = format!("{store}/refs/register/tmp/other");
                let mut left = |who: Option<Locked>, time: u64| {
                    fs::create_dir_all(file.rsplit_once('/').unwrap().0).unwrap();
                    fs::write(&file, content).unwrap();
                    fs::write(&of_others, content).unwrap();
                    watched.time = Some(time);
                    let mut asked = Store::new(&mut watched, layout, Limits::default());
                    let found = asked.leftovers(who.unwrap_or(Locked::Held)).unwrap();
                    let tidied = match who {
                        Some(lock) => asked.tidy(lock),
                        None => asked.tidy_undisturbed(),
                    };
                    let tidied = tidied.unwrap();
                    assert_eq!(tidied.problem, None);
                    let counts = [&found, &tidied.removed].map(|of| of.of(Leftover::TemporaryRef));
                    assert_eq!(counts[0], counts[1], "{who:?}");
                    assert_eq!(fs::exists(&file).unwrap(), counts[0] == 0, "{who:?}");
                    // Whose the other one is nobody knows.
                    assert!(fs::exists(&of_others).unwrap());
                    counts[0]
                };
                assert_eq!(left(Some(Locked::Held), LEFT), 1);
                assert_eq!(left(None, LEFT), 1);
                assert_eq!(left(Some(Locked::Unsupported), LEFT + HOUR / 2), 0);
                assert_eq!(left(Some(Locked::Unsupported), LEFT + 2 * HOUR), 1);
                fs::remove_file(&of_others).unwrap();
                let mut store = Store::new(&mut watched, layout, Limits::default());
                assert!(store.pack(Locked::Held).is_ok(), "{content:?}");
            }
        }
    }
}

// REQ-STORE-007, REQ-LEDGER-001: a temporary ref of our own shape can stand for the ledger or a session, if somebody with
// access to the store made it so. It goes, and what it stands for stays, whoever tidies up.
#[test]
fn a_symbolic_temporary_ref_goes_without_the_ref_that_it_stands_for() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let (of, text) = (session(1), redacted("text"));
        let mut plan = adding(None, vec![link(1, 1, 0)]);
        plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
            .unwrap();
        moves(fixture.apply(&plan));
        let clean = all_refs(&store);
        let session_name = session_ref(of.id().as_str()).unwrap();
        for target in [LEDGER_REF, &session_name] {
            for who in [Some(Locked::Held), Some(Locked::Unsupported), None] {
                // Far more than an hour old, so that it goes without locks too.
                let name = "refs/register/tmp/1-2-3/ledger";
                fixture.git(&["symbolic-ref", name, target]);
                assert_ne!(all_refs(&store), clean);
                let tidied = match who {
                    Some(lock) => fixture.store().tidy(lock),
                    None => fixture.store().tidy_undisturbed(),
                };
                let tidied = tidied.unwrap();
                assert_eq!(tidied.removed.of(Leftover::TemporaryRef), 1, "{who:?}");
                assert_eq!(tidied.problem, None, "{who:?}");
                assert_eq!(all_refs(&store), clean, "{who:?} {target}");
            }
        }
    }
}

// REQ-STORE-007, REQ-LEDGER-001: the same where a writer takes its own temporary refs back. Another writer brought the
// ledger to the same commit, and the temporary ref was made to stand for it.
#[test]
fn a_writer_that_gives_up_takes_nothing_but_its_temporary_refs() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
        let plan = adding(first.ledger.clone(), vec![link(2, 1, 0)]);
        let mut watched = Watched::new(host(&fixture.code));
        let directory = store.clone();
        let happens = move || {
            let args = [
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/register/tmp",
            ];
            let printed = plant::git_with(&directory, &args, b"");
            let (name, id) = printed.split_once(' ').unwrap();
            plant::point(&directory, LEDGER_REF, id);
            plant::git_with(&directory, &["symbolic-ref", name, LEDGER_REF], b"");
        };
        watched.before = Some(("update-ref", Box::new(happens)));
        let applied = watched.apply(&fixture.layout, &plan, Locked::Held);
        assert_eq!(applied, Ok(Applied::Moved));
        let head = fixture.head().expect("the ledger is still there");
        assert_ne!(Some(&head), first.ledger.as_ref());
        let expected = format!("{LEDGER_REF} {}", head.as_str());
        assert_eq!(all_refs(&store), expected);
    }
}

// REQ-NFR-008, REQ-STORE-007: only the exact name is the ledger, or the session. A ref below it or beside it, whole,
// without its object or without an ID, is neither the one nor damage to it.
#[test]
fn a_ref_below_a_name_is_not_taken_for_the_name() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let of = session(1);
        let text = redacted("text");
        let session_name = session_ref(of.id().as_str()).unwrap();
        let mut plan = adding(None, vec![link(1, 1, 0)]);
        plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
            .unwrap();
        let first = moves(fixture.apply(&plan));
        let ledger = first.ledger.clone().unwrap();
        let session_id = first.sessions[of.id()].clone().unwrap();
        let other = moves(fixture.apply(&adding(Some(ledger.clone()), vec![link(2, 1, 0)])));
        let other = other.ledger.unwrap();
        let nobody = "1".repeat(other.as_str().len());
        let real = [
            (LEDGER_REF, ledger.as_str()),
            (&*session_name, session_id.as_str()),
        ];
        for (is_there, refs) in [(false, &[][..]), (true, &real)] {
            for of_other in [other.as_str(), &nobody, "nonsense"] {
                // In one file, because Git by itself makes no ref below another.
                fs::remove_dir_all(format!("{store}/refs/register")).unwrap_or_default();
                let mut packed = String::new();
                for (name, id) in refs {
                    packed += &format!("{id} {name}\n");
                }
                for (name, _) in real {
                    if of_other == "nonsense" {
                        fs::create_dir_all(format!("{store}/{name}")).unwrap();
                        fs::write(format!("{store}/{name}/x"), of_other).unwrap();
                        fs::write(format!("{store}/{name}2"), of_other).unwrap();
                    } else {
                        packed += &format!("{of_other} {name}/x\n{of_other} {name}2\n");
                    }
                }
                fs::write(format!("{store}/packed-refs"), packed).unwrap();
                let what = format!("{format} {is_there} {of_other}");
                let expected = is_there.then(|| ledger.clone());
                assert_eq!(fixture.store().ledger_head(), Ok(expected), "{what}");
                let read = fixture.store().read_session(&of).unwrap();
                assert_eq!(read.is_some(), is_there, "{what}");
                // A writer reads the refs together. This plan is of no ledger and no session, or already done.
                let applied = fixture.apply(&plan);
                match is_there {
                    true => assert_eq!(applied, Ok(Applied::Done(Default::default())), "{what}"),
                    // Git keeps the place of the ledger for the ref below it.
                    false => assert!(
                        matches!(
                            applied,
                            Err(StoreError::Host(HostError::GitFailed {
                                operation: "update-ref",
                                ..
                            }))
                        ),
                        "{what}: {applied:?}"
                    ),
                }
            }
        }
    }
}

// REQ-NFR-008: a line that is no name and ID is not Git's, and is not passed over like a strange name.
#[test]
fn a_ref_listing_that_git_would_not_give_is_an_error() {
    let fixture = Fixture::new("sha1");
    let id = "1".repeat(40);
    let name = "refs/register/tmp/1-2-3/ledger";
    let answers = [
        (String::new(), Some(0)),
        (format!("{name}x {id}\n"), Some(1)),
        (format!("refs/register/tmp/\u{fe}\u{1f600} {id}\n"), Some(1)),
        (format!("refs/register/tmp {id}\n"), Some(0)),
        (format!("{name}\n"), None),
        (format!("{name} \n"), None),
        (format!("{name} {id}0\n"), None),
        (format!("{name}  {id}\n"), None),
        (format!("{name} {id}\n\n"), None),
        (format!("{id}\n{name}x {id}\n"), None),
    ];
    let mut answers = answers
        .map(|(printed, strange)| (printed.into_bytes(), strange))
        .to_vec();
    // One that is not text and no temporary ref either is nobody's to count.
    let elsewhere = [b"refs/register/sessions/\xff ", id.as_bytes(), b"\n"].concat();
    answers.push((elsewhere, Some(0)));
    for (printed, strange) in answers {
        let mut watched = Watched::new(host(&fixture.code));
        let output = Output {
            status: 0,
            stdout: printed.clone(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("for-each-ref", output));
        let mut store = register_host::Store::new(
            &mut watched,
            &fixture.layout,
            register_host::Limits::default(),
        );
        let operation = "for-each-ref";
        let expected = match strange {
            Some(strange_refs) => Ok(Tidied {
                strange_refs,
                ..Tidied::default()
            }),
            None => Err(StoreError::Unexpected { operation }),
        };
        assert_eq!(
            store.tidy(Locked::Held),
            expected,
            "{}",
            printed.escape_ascii()
        );
    }
}
