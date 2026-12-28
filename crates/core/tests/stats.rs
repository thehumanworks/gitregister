//! `register_core::stats`: what `stats` counts and in which order it is given (REQ-QUERY-008, FORMATS section 8).

mod support;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::SessionKey;
use register_core::stats::{Commit, Count, MOST_BYTES, Paths, Provider, Stats, TooManyNames};
use support::{Rng, check};

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn count(commits: u64, linked: u64) -> Count {
    Count { commits, linked }
}

// REQ-QUERY-008, FORMATS section 8 (`stats`): by linked commits, then by commits, both falling, then by name.
#[test]
fn the_order_of_what_is_counted() {
    let session = key("codex:one");
    let mut stats = Stats::default();
    // The name, the commits, and how many of them are linked.
    let rows = [
        ("c", 5, 1),
        ("a", 2, 1),
        ("e", 9, 0),
        ("b", 2, 1),
        ("d", 2, 2),
        ("B", 2, 1),
    ];
    for (name, commits, linked) in rows {
        for number in 0..commits {
            let sessions = if number < linked {
                vec![&session]
            } else {
                Vec::new()
            };
            let commit = Commit {
                sessions,
                author: Some(name),
                paths: BTreeSet::from([name.as_bytes()]),
                ..Commit::default()
            };
            stats.add(&commit).unwrap();
        }
    }
    let expected = [
        ("d", count(2, 2)),
        ("c", count(5, 1)),
        ("B", count(2, 1)),
        ("a", count(2, 1)),
        ("b", count(2, 1)),
        ("e", count(9, 0)),
    ];
    assert_eq!(stats.authors(), expected);
    let paths = expected.map(|(name, count)| (name.as_bytes(), count));
    assert_eq!(
        stats.paths(),
        Paths {
            first: paths.to_vec(),
            others: (0, count(0, 0))
        }
    );
    assert_eq!(stats.all(), count(22, 6));
}

// REQ-QUERY-008: a session is counted once, a commit once for each agent, and only what is linked counts for an agent.
#[test]
fn the_agents() {
    let [a1, a2, b1, c1] = ["a:1", "a:2", "b:1", "c:1"].map(key);
    let mut stats = Stats::default();
    for (sessions, names_one) in [
        (vec![&a1, &a2], false),
        (vec![&a1, &b1], true),
        (vec![&b1], false),
        (vec![&c1], false),
        (vec![], true),
        (vec![], false),
    ] {
        stats
            .add(&Commit {
                sessions,
                names_one,
                ..Commit::default()
            })
            .unwrap();
    }
    let provider = |kind, commits, sessions| Provider {
        kind,
        commits,
        sessions,
    };
    assert_eq!(
        stats.providers(),
        [
            provider("a", 2, 2),
            provider("b", 2, 1),
            provider("c", 1, 1)
        ]
    );
    assert_eq!((stats.all(), stats.named_only()), (count(6, 4), 1));
    assert!(stats.authors().is_empty());
}

// REQ-QUERY-008, FORMATS section 8: the twenty-first path is one of the others, and a commit that touches several of these is
// one commit.
#[test]
fn the_paths_after_the_twentieth() {
    let session = key("codex:one");
    let names: Vec<String> = (0..23).map(|number| format!("d{number:02}")).collect();
    let mut stats = Stats::default();
    for name in &names {
        let commit = Commit {
            sessions: vec![&session],
            paths: BTreeSet::from([name.as_bytes()]),
            ..Commit::default()
        };
        stats.add(&commit).unwrap();
    }
    // One commit touches a named path and two of the others, and one all three others.
    for touched in [&["d00", "d20", "d22"][..], &["d20", "d21", "d22"]] {
        let commit = Commit {
            paths: touched.iter().map(|name| name.as_bytes()).collect(),
            ..Commit::default()
        };
        stats.add(&commit).unwrap();
    }
    let paths = stats.paths();
    // d20 and d22 have three commits now and d21 and d00 two, so these four are named.
    let first: Vec<&[u8]> = paths.first.iter().map(|(name, _)| *name).collect();
    assert_eq!(first.len(), 20);
    assert_eq!(first[..5], [&b"d20"[..], b"d22", b"d00", b"d21", b"d01"]);
    assert_eq!(paths.others, (3, count(3, 3)));

    let mut stats = Stats::default();
    for name in &names {
        let paths = [&names[..20], &names[20..]].concat();
        let paths = paths.iter().map(String::as_bytes).collect();
        let sessions = if name < &names[20] {
            vec![&session]
        } else {
            Vec::new()
        };
        stats
            .add(&Commit {
                sessions,
                paths,
                ..Commit::default()
            })
            .unwrap();
    }
    assert_eq!(stats.paths().others, (3, count(23, 20)));
}

// REQ-NFR-008: the names of a hostile history do not fill the memory.
#[test]
fn the_names_have_a_limit() {
    let mut stats = Stats::default();
    let half = "x".repeat(MOST_BYTES / 2);
    let add = |stats: &mut Stats, author: &str, path: &str| {
        stats.add(&Commit {
            author: Some(author),
            paths: BTreeSet::from([path.as_bytes()]),
            ..Commit::default()
        })
    };
    // An honest history of long names fits.
    assert_eq!(MOST_BYTES, 16_777_216);
    // The limit itself is within it. Beside its bytes a name takes 48.
    let most = "x".repeat(MOST_BYTES - 48);
    let alone = |author: &str| {
        let author = Some(author);
        Stats::default().add(&Commit {
            author,
            ..Commit::default()
        })
    };
    assert_eq!(alone(&most), Ok(()));
    assert_eq!(alone(&(most + "x")), Err(TooManyNames));
    // A name that is there already takes no more room.
    for _ in 0..100 {
        assert_eq!(add(&mut stats, &half, "p"), Ok(()));
    }
    assert_eq!(add(&mut stats, &half, &half), Err(TooManyNames));
    let mut stats = Stats::default();
    let mut refused = false;
    // Each commit touches another half of a thousand paths.
    let names: Vec<String> = (0..1_000).map(|number| number.to_string()).collect();
    for number in 0..20_000_u64 {
        let mut rng = Rng::new(number);
        let paths = names.iter().filter(|_| *rng.pick(&[true, false]));
        let commit = Commit {
            paths: paths.map(String::as_bytes).collect(),
            ..Commit::default()
        };
        if stats.add(&commit).is_err() {
            refused = true;
            break;
        }
    }
    assert!(refused);
}

/// A commit of a generated history: its sessions, whether it names one, its author and its paths.
type Made = (Vec<usize>, bool, Option<usize>, BTreeSet<usize>);

// REQ-QUERY-008: for any history the numbers are those of a count that goes through all commits for each row.
#[test]
fn any_history_is_counted() {
    let keys: Vec<SessionKey> = (0..9)
        .map(|number| key(&format!("{}:{number}", ["a", "b", "c"][number % 3])))
        .collect();
    let name = |number: usize| format!("n{number}");
    let any = |rng: &mut Rng, size: usize| -> Vec<Made> {
        let made = |_| {
            let sessions: BTreeSet<usize> = (0..rng.below(4).saturating_sub(1))
                .map(|_| rng.below(9))
                .collect();
            let paths = (0..rng.below(5)).map(|_| rng.below(30)).collect();
            (
                sessions.into_iter().collect(),
                rng.below(3) == 0,
                (rng.below(9) > 0).then(|| rng.below(6)),
                paths,
            )
        };
        (0..size).map(made).collect()
    };
    check(3_000, 60, any, |history| {
        let mut stats = Stats::default();
        for (sessions, names_one, author, paths) in history {
            let author = author.map(name);
            let paths: Vec<String> = paths.iter().map(|path| name(*path)).collect();
            let commit = Commit {
                sessions: sessions.iter().map(|at| &keys[*at]).collect(),
                names_one: *names_one,
                author: author.as_deref(),
                paths: paths.iter().map(String::as_bytes).collect(),
            };
            stats.add(&commit).unwrap();
        }
        let of = |takes: &dyn Fn(&Made) -> bool| {
            let taken = history.iter().filter(|one| takes(one));
            let linked = taken.clone().filter(|one| !one.0.is_empty());
            count(taken.count() as u64, linked.count() as u64)
        };
        let sorted = |mut rows: Vec<(String, Count)>| {
            rows.retain(|(_, count)| count.commits > 0);
            rows.sort_by_key(|(name, count)| {
                (Reverse(count.linked), Reverse(count.commits), name.clone())
            });
            rows
        };
        let authors = sorted(
            (0..6)
                .map(|n| (name(n), of(&|one| one.2 == Some(n))))
                .collect(),
        );
        let paths = sorted(
            (0..30)
                .map(|n| (name(n), of(&|one| one.3.contains(&n))))
                .collect(),
        );
        let (first, rest) = paths.split_at(paths.len().min(20));
        let rest: BTreeSet<&String> = rest.iter().map(|(name, _)| name).collect();
        let others = of(&|one| one.3.iter().any(|path| rest.contains(&name(*path))));
        let mut providers: BTreeMap<&str, (u64, BTreeSet<usize>)> = BTreeMap::new();
        for (sessions, ..) in history {
            let kinds: BTreeSet<&str> = sessions.iter().map(|at| keys[*at].provider()).collect();
            for kind in kinds {
                providers.entry(kind).or_default().0 += 1;
            }
            for at in sessions {
                providers
                    .entry(keys[*at].provider())
                    .or_default()
                    .1
                    .insert(*at);
            }
        }
        let mut providers: Vec<Provider<'_>> = providers
            .into_iter()
            .map(|(kind, (commits, sessions))| Provider {
                kind,
                commits,
                sessions: sessions.len() as u64,
            })
            .collect();
        providers.sort_by_key(|one| Reverse(one.commits));
        let given = stats.paths();
        let named = |rows: &[(&[u8], Count)]| -> Vec<(String, Count)> {
            let text = |name: &[u8]| String::from_utf8(name.to_vec()).unwrap();
            rows.iter()
                .map(|(name, count)| (text(name), *count))
                .collect()
        };
        stats.all() == of(&|_| true)
            && stats.named_only() == of(&|one| one.0.is_empty() && one.1).commits
            && stats
                .authors()
                .iter()
                .map(|(a, c)| (a.to_string(), *c))
                .eq(authors)
            && named(&given.first) == first
            && given.others == (rest.len() as u64, others)
            && stats.providers() == providers
    });
}
