//! The store has a commit whole by itself, whatever the code repository has already: acceptance (b). Git leaves out of a
//! fetch what is there, and ends with 0.

use register_core::ids::CommitId;
use register_core::sync::transport::{Change, RemoteRef};
use register_host::transport::{End, Fetched, TransportError};
use register_host::{Limits, StoreError};

use crate::support::git;
use crate::{Clone, Field, LEDGER, PROJECT, assert_same, each_git, make_commit, session};

/// The remote's ledger: two commits with a file that has the bytes of a file of the project.
fn published(field: &Field) -> (Clone, CommitId, CommitId) {
    let mut a = field.clone("a");
    let first = a.commit(&[("one", PROJECT), ("two", "2\n")], &[]);
    let second = a.commit(&[("one", PROJECT), ("three", "3\n")], &[&first]);
    a.publish(&first, None);
    a.publish(&second, Some(&first));
    (a, first, second)
}

/// Every kind of clone.
const KINDS: [(&str, &[&str]); 5] = [
    ("full", &[]),
    ("shallow", &["--depth=1"]),
    ("blobless", &["--filter=blob:none"]),
    ("treeless", &["--filter=tree:0"]),
    ("shallow-blobless", &["--depth=1", "--filter=blob:none"]),
];

// REQ-NFR-009, REQ-SYNC-006, REQ-PRIV-001: also with what somebody fetched by hand, which in a clone with a filter is
// there without its files.
#[test]
fn the_store_is_whole_in_every_clone_whatever_it_has() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            let (_a, first, second) = published(&field);
            for (kind, options) in KINDS {
                if format == "sha256" && kind != "full" {
                    continue;
                }
                // Nothing; the earlier commit under a ref; the wanted one, with its history or cut off.
                for by_hand in ["nothing", "earlier", "wanted", "shallow"] {
                    let name = format!("{kind}-{by_hand}");
                    let mut b = field.clone_with(&name, options);
                    let place = "refs/kept/ledger";
                    let wanted = format!("{LEDGER}:{place}");
                    match by_hand {
                        "nothing" => {}
                        "shallow" => drop(git(
                            &b.code,
                            &["fetch", "-q", "--depth=1", "origin", &wanted],
                        )),
                        _ => {
                            git(&b.code, &["fetch", "-q", "origin", &wanted]);
                            if by_hand == "earlier" {
                                let first = git(&b.code, &["rev-parse", &format!("{place}~1")]);
                                git(&b.code, &["update-ref", place, first.trim_end()]);
                                git(
                                    &b.code,
                                    &["-c", "gc.reflogExpire=now", "gc", "-q", "--prune=now"],
                                );
                            }
                        }
                    }
                    let before = b.footprint();
                    eprintln!("{format} {name}");
                    assert_eq!(b.fetch_ledger(None), second);
                    assert_same(&before, &b.footprint());

                    // Again when it is there, and with the earlier one as what the store has.
                    b.fetch_ledger(None);
                    b.fetch_ledger(Some(&first));
                    assert_same(&before, &b.footprint());
                }
            }
        }
    });
}

// REQ-NFR-009: the remote is cut off itself, so nobody has the first commit.
#[test]
fn what_nobody_has_is_named() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (_a, first, second) = published(&field);
        let cut = field.at("cut.git");
        let url = field.url();
        git("/", &["clone", "-q", "--bare", "--depth=1", &url, &cut]);
        let ledger = format!("{LEDGER}:{LEDGER}");
        git(&cut, &["fetch", "-q", "--depth=1", &url, &ledger]);
        let mut b = field.clone("b");
        git(&b.code, &["config", "remote.origin.url", &cut]);
        let before = b.footprint();
        let failed = b.fetch(&RemoteRef::ledger(), &second, None);
        let commit = second.clone();
        // Git 2.34 gives up at a commit that is not there, without its name.
        let missing = program.is_empty().then(|| first.as_str().to_string());
        assert_eq!(failed, Err(TransportError::Incomplete { commit, missing }));
        assert_same(&before, &b.footprint());
    });
}

// ARCHITECTURE 7.2, REQ-NFR-008: acceptance of the limits. Nothing is copied from a commit that is larger than they are.
#[test]
fn nothing_is_copied_from_a_commit_that_is_too_large() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let files = [
            ("one", "1234\n"),
            ("transcript", "12345678\n"),
            ("three", "3\n"),
        ];
        let one = a.commit(&files, &[]);
        a.publish(&one, None);
        let name = session('7');
        assert_eq!(
            a.push_one(Change::write(name.clone(), one.clone(), None)),
            End::Taken
        );
        let mut b = field.clone("b");
        git(
            &b.code,
            &[
                "fetch",
                "-q",
                "origin",
                &format!("{LEDGER}:refs/kept/ledger"),
            ],
        );
        let most = Limits {
            ledger_files: 3,
            ledger_bytes: 16,
            session_files: 3,
            transcript_bytes: 9,
        };
        let nothing = Limits {
            ledger_files: 0,
            ledger_bytes: 0,
            session_files: 0,
            transcript_bytes: 0,
        };
        let ledger = RemoteRef::ledger();
        for (name, limits, limit) in [
            // The limits of the other kind do not count.
            (
                &ledger,
                Limits {
                    ledger_files: 2,
                    ..most
                },
                2,
            ),
            (
                &ledger,
                Limits {
                    ledger_bytes: 15,
                    ..most
                },
                15,
            ),
            (
                &name,
                Limits {
                    session_files: 2,
                    ..most
                },
                2,
            ),
            (
                &name,
                Limits {
                    transcript_bytes: 8,
                    ..most
                },
                8,
            ),
        ] {
            let failed = b.fetch_with(name, &one, None, limits);
            let commit = one.clone();
            assert_eq!(
                failed,
                Err(TransportError::Store(StoreError::TooLarge {
                    commit,
                    limit
                }))
            );
            assert_eq!(b.packs().len(), 0);
        }
        let of_ledger = Limits {
            ledger_files: 3,
            ledger_bytes: 16,
            ..nothing
        };
        assert_eq!(
            b.fetch_with(&ledger, &one, None, of_ledger),
            Ok(Fetched::Whole)
        );
        b.assert_whole(&one);
        std::fs::remove_dir_all(b.layout.register()).unwrap();
        let mut b = field.open(&b.code);
        let of_session = Limits {
            session_files: 3,
            transcript_bytes: 9,
            ..nothing
        };
        assert_eq!(
            b.fetch_with(&name, &one, None, of_session),
            Ok(Fetched::Whole)
        );
        b.assert_whole(&one);
    });
}

// REQ-NFR-009: the pack is made of what is missing alone.
#[test]
fn only_what_is_missing_is_copied() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (_a, first, second) = published(&field);
        let mut b = field.clone("b");
        git(
            &b.code,
            &[
                "fetch",
                "-q",
                "origin",
                &format!("{LEDGER}:refs/kept/ledger"),
            ],
        );
        // The store has the files of the first commit, made here.
        make_commit(&b.layout.store(), &[("one", PROJECT), ("two", "2\n")], &[]);
        assert_eq!(b.fetch_ledger(None), second);
        // The commit, its two trees and one file.
        assert_eq!(
            b.packs().iter().map(Vec::len).collect::<Vec<_>>(),
            [4],
            "{first:?}"
        );
    });
}

// REQ-NFR-008: the host takes no more than so much from a program at once, so a large ledger is copied in parts.
#[test]
fn what_is_large_is_copied_in_parts() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        // Two of them are more than 64 MiB, and none is alone.
        let large = |last: &str| "0".repeat(33 * 1024 * 1024) + last;
        let (x, y, z) = (large("x"), large("y"), large("z"));
        let one = a.commit(&[("x", &x), ("y", &y), ("z", &z)], &[]);
        a.publish(&one, None);
        let mut b = field.clone("b");
        let wanted = format!("{LEDGER}:refs/kept/ledger");
        git(&b.code, &["fetch", "-q", "origin", &wanted]);
        let fetched = b.fetch(&RemoteRef::ledger(), &one, None);
        assert_eq!(fetched, Ok(Fetched::Whole));
        let mut sizes: Vec<usize> = b.packs().iter().map(Vec::len).collect();
        sizes.sort_unstable();
        // The commit and its trees go with the first.
        assert_eq!(sizes, [1, 1, 4]);
    });
}

// REQ-STORE-003: Git ends the path of an object directory at a `:`, unless the path is in quotes.
#[test]
fn any_character_in_the_path_is_right() {
    each_git(|program| {
        let field = Field::below(program, "sha1", "a:b \"c\\d'$e");
        let (_a, _, second) = published(&field);
        let mut b = field.clone("b");
        git(
            &b.code,
            &[
                "fetch",
                "-q",
                "origin",
                &format!("{LEDGER}:refs/kept/ledger"),
            ],
        );
        let before = b.footprint();
        // That it is too large shows that it was found here, and not fetched with this repository out of sight.
        let few = Limits {
            ledger_files: 1,
            ..Limits::default()
        };
        let commit = second.clone();
        let too_large = StoreError::TooLarge { commit, limit: 1 };
        assert_eq!(
            b.fetch_with(&RemoteRef::ledger(), &second, None, few),
            Err(TransportError::Store(too_large))
        );
        assert_eq!(b.fetch_ledger(None), second);
        assert_same(&before, &b.footprint());
        let next = b.commit(&[("next", "4\n")], &[&second]);
        b.publish(&next, Some(&second));
        assert_eq!(field.value(LEDGER), next.as_str());
    });
}
