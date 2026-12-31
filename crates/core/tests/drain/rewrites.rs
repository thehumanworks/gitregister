//! What amend and rebase do to the links (ARCHITECTURE section 5.4): the copies as such, and whole drains of the events.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Opening, States, begin};
use register_core::drain::{
    Carried, Copied, Fault, MAX_PAIRS, Parsed, Replaced, Replacements, Sessions, Standing, Tried,
    batch, copy_links,
};
use register_core::event::{Body, Pairs, Phase, Rewrite};
use register_core::ids::{CommitId, SessionKey};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::Rewrite as How;
use register_core::record::{self, Evidence, Link, LinkKind, Record, Void};
use register_kernel::sha256::hex_digest;

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, file, key, name, path, session, time,
};
use crate::format::{edit, header, moment};
use crate::support::{Rng, check};
use crate::world::World;

/// A commit by a letter: small ones are old commits.
fn id(letter: char) -> CommitId {
    commit_id('c', letter as usize)
}

/// The letter of a commit of these tests.
fn letter(id: &CommitId) -> char {
    let number = u32::from_str_radix(id.as_str().trim_start_matches('c'), 16).unwrap();
    char::from_u32(number).unwrap()
}

fn link_of(commit: CommitId, session: &str, kind: LinkKind, origin: Option<CommitId>) -> Record {
    let evidence = match kind {
        LinkKind::Agent => vec![Evidence::ToolCommit],
        LinkKind::Assisted => vec![Evidence::Files(1)],
        LinkKind::Rewritten => vec![Evidence::Rewrite(How::Rebase)],
        _ => vec![],
    };
    let link = Link::new(
        commit,
        key(session),
        kind,
        evidence,
        origin,
        vec![],
        time(1),
    );
    Record::new(record::Body::Link(link.unwrap())).unwrap()
}

/// `a one agent` is a link of the commit `a`, `a one rewritten z` one that has an origin, `a one void` a void, and
/// `a one again` the void with the manual link that answers it.
fn ledger(words: &[&str]) -> Ledger {
    let mut ledger = Ledger::new();
    for line in words {
        let words: Vec<&str> = line.split(' ').collect();
        let commit = id(words[0].chars().next().unwrap());
        let session = format!("claude-code:{}", words[1]);
        let origin = words
            .get(3)
            .map(|origin| id(origin.chars().next().unwrap()));
        match words[2] {
            "void" | "again" => {
                let void = Void::new(commit.clone(), key(&session), time(2));
                ledger.insert(Record::new(record::Body::Void(void)).unwrap());
                if words[2] == "again" {
                    for record in ledger.plan_link(&commit, &key(&session), time(3)).unwrap() {
                        ledger.insert(record);
                    }
                }
            }
            kind => {
                let kind = match kind {
                    "agent" => LinkKind::Agent,
                    "assisted" => LinkKind::Assisted,
                    "manual" => LinkKind::Manual,
                    "rewritten" => LinkKind::Rewritten,
                    other => panic!("{other}"),
                };
                ledger.insert(link_of(commit, &session, kind, origin));
            }
        }
    }
    ledger
}

/// A link as `B one < a amend 5`: the commit, the session, the origin, how, and when.
fn say(link: &Link) -> String {
    assert_eq!(link.kind(), LinkKind::Rewritten);
    let [Evidence::Rewrite(how)] = link.evidence() else {
        panic!("{link:?}");
    };
    let how = match how {
        How::Amend => "amend",
        How::Rebase => "rebase",
    };
    let session = link.session().as_str().trim_start_matches("claude-code:");
    let (commit, origin) = (letter(link.commit()), letter(link.origin().unwrap()));
    format!(
        "{commit} {session} < {origin} {how} {}",
        link.at().seconds()
    )
}

/// The replacements that `a>B amend 5` and the like state.
fn copies(replaced: &[&str], ledger: &Ledger, passed: &Sessions, gone: &str) -> Copied {
    copies_through(replaced, ledger, passed, gone, "")
}

/// The same with the commits of `unseen`, which Git can have made on the way to a squash.
fn copies_through(
    replaced: &[&str],
    ledger: &Ledger,
    passed: &Sessions,
    gone: &str,
    unseen: &str,
) -> Copied {
    let parse = |line: &&str| {
        let words: Vec<&str> = line.split(' ').collect();
        let (old, new) = words[0].split_once('>').unwrap();
        let of = |text: &str| id(text.chars().next().unwrap());
        let how = match words[1] {
            "amend" => How::Amend,
            _ => How::Rebase,
        };
        (of(old), of(new), how, time(words[2].parse().unwrap()))
    };
    let all: Vec<_> = replaced.iter().map(parse).collect();
    let here = all.iter().map(|(_, new, ..)| new.clone());
    let here: BTreeSet<CommitId> = here.filter(|new| !gone.contains(letter(new))).collect();
    let replaced = all.iter().map(|(old, new, how, at)| Replaced {
        old,
        new,
        how: *how,
        at: *at,
    });
    copy_links(
        replaced,
        ledger,
        passed,
        &here,
        &unseen.chars().map(id).collect(),
    )
    .unwrap()
}

fn said(copied: &Copied) -> Vec<String> {
    let mut said: Vec<String> = copied.links.iter().map(say).collect();
    said.sort();
    said
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): one case for each way in which Git replaces commits.
#[test]
fn each_link_of_an_old_commit_is_copied() {
    struct Case<'a> {
        what: &'a str,
        ledger: &'a [&'a str],
        replaced: &'a [&'a str],
        /// The new commits that no ref reaches.
        gone: &'a str,
        links: &'a [&'a str],
    }
    let three = &["a one agent", "b two assisted", "c one agent"];
    let cases = [
        Case {
            what: "amend",
            ledger: &["a one agent"],
            replaced: &["a>A amend 5"],
            gone: "",
            links: &["A one < a amend 5"],
        },
        Case {
            what: "a rebase of three, also when it reorders or rewords them",
            ledger: three,
            replaced: &["c>A rebase 5", "a>B rebase 5", "b>C rebase 5"],
            gone: "",
            links: &[
                "A one < c rebase 5",
                "B one < a rebase 5",
                "C two < b rebase 5",
            ],
        },
        Case {
            what: "a squash of three into one",
            ledger: three,
            replaced: &["a>D rebase 5", "b>D rebase 5", "c>D rebase 5"],
            gone: "",
            links: &[
                "D one < a rebase 5",
                "D one < c rebase 5",
                "D two < b rebase 5",
            ],
        },
        Case {
            what: "a fixup without a session",
            ledger: &["a one agent"],
            replaced: &["a>D rebase 5", "f>D rebase 5"],
            gone: "",
            links: &["D one < a rebase 5"],
        },
        Case {
            what: "a chain",
            ledger: &["a one agent"],
            replaced: &["a>B amend 5", "b>B amend 6", "B>C amend 7"],
            gone: "",
            links: &["B one < a amend 5", "C one < B amend 7"],
        },
        Case {
            what: "a chain in the other order, whose middle has a session of its own",
            ledger: &["a one agent", "B two agent"],
            replaced: &["B>C rebase 7", "a>B amend 5"],
            gone: "",
            links: &[
                "B one < a amend 5",
                "C one < B rebase 7",
                "C two < B rebase 7",
            ],
        },
        Case {
            what: "a chain whose middle is gone",
            ledger: &["a one agent"],
            replaced: &["a>B amend 5", "B>C amend 7"],
            gone: "B",
            links: &["C one < B amend 7"],
        },
        Case {
            what: "a squash as Git makes it, by amending commits that nobody keeps",
            ledger: &["a one agent", "b two assisted"],
            replaced: &["a>t amend 5", "t>D amend 6", "a>D rebase 7", "b>D rebase 7"],
            gone: "t",
            links: &["D one < a rebase 7", "D two < b rebase 7"],
        },
        Case {
            what: "the same with a link of its own for the commit that is gone",
            ledger: &["a one agent", "t one agent"],
            replaced: &["t>D amend 6", "a>D rebase 7"],
            gone: "t",
            links: &["D one < a rebase 7", "D one < t amend 6"],
        },
        Case {
            what: "a pair twice, at two times",
            ledger: &["a one agent"],
            replaced: &["a>A amend 6", "a>A amend 5"],
            gone: "",
            links: &["A one < a amend 5"],
        },
        Case {
            what: "a pair by both ways",
            ledger: &["a one agent"],
            replaced: &["a>A amend 6", "a>A rebase 5"],
            gone: "",
            links: &["A one < a amend 6", "A one < a rebase 5"],
        },
        Case {
            what: "every kind of link, one copy for each session",
            ledger: &["a one manual", "a one agent", "a two rewritten z"],
            replaced: &["a>A amend 5"],
            gone: "",
            links: &["A one < a amend 5", "A two < a amend 5"],
        },
        Case {
            what: "a withdrawn pair of the old commit",
            ledger: &["a one agent", "a one void", "a two agent"],
            replaced: &["a>A amend 5"],
            gone: "",
            links: &["A two < a amend 5"],
        },
        Case {
            what: "one that was linked again by hand",
            ledger: &["a one agent", "a one again"],
            replaced: &["a>A amend 5"],
            gone: "",
            links: &["A one < a amend 5"],
        },
        Case {
            what: "a pair that is withdrawn in the middle of a chain",
            ledger: &["a one agent", "B one void"],
            replaced: &["a>B amend 5", "B>C amend 6"],
            gone: "",
            links: &[],
        },
        Case {
            what: "no links, the same commit, and a new one that is gone",
            ledger: &["b one agent", "c one agent"],
            replaced: &["a>A amend 5", "b>b rebase 5", "c>C amend 5"],
            gone: "C",
            links: &[],
        },
        Case {
            what: "a circle",
            ledger: &["a one agent"],
            replaced: &["a>B rebase 5", "B>a rebase 6"],
            gone: "",
            links: &["B one < a rebase 5", "a one < B rebase 6"],
        },
        Case {
            what: "nothing",
            ledger: &["a one agent"],
            replaced: &[],
            gone: "",
            links: &[],
        },
    ];
    for case in cases {
        let ledger = ledger(case.ledger);
        let copied = copies(case.replaced, &ledger, &Sessions::new(), case.gone);
        assert_eq!(said(&copied), case.links, "{}", case.what);
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): `T` and `U` are commits that Git made on the way to a squash and that no ref
// reaches. Each case has the ledger, the replacements and the links of the new commits: the origins are the commits that led to
// `T`, and `T` is one only when it has a link itself or nothing is known of what led to it.
#[test]
fn what_led_to_an_unseen_commit_is_the_origin() {
    type Lines<'a> = &'a [&'a str];
    let both: Lines<'_> = &["a one agent", "b one agent"];
    let picked: Lines<'_> = &["a>T rebase 5", "T>N amend 6", "b>N rebase 7"];
    let cases: [(Lines<'_>, Lines<'_>, Lines<'_>); 18] = [
        // `pick a`, `exec true`, `fixup b` onto another base.
        (both, picked, &["N one < a rebase 5", "N one < b rebase 7"]),
        (&["a one agent"], picked, &["N one < a rebase 5"]),
        (&["b one agent"], picked, &["N one < b rebase 7"]),
        (
            &["a one agent", "b two agent"],
            picked,
            &["N one < a rebase 5", "N two < b rebase 7"],
        ),
        // `pick a`, `fixup b`, `break`, `fixup c`.
        (
            &["a one agent", "b one agent", "c one agent"],
            &[
                "a>T rebase 5",
                "b>T rebase 5",
                "T>N amend 6",
                "c>N rebase 7",
            ],
            &[
                "N one < a rebase 5",
                "N one < b rebase 5",
                "N one < c rebase 7",
            ],
        ),
        // More than one on the way, in any order.
        (
            both,
            &["U>N amend 7", "T>U amend 6", "a>T rebase 5", "b>U rebase 8"],
            &["N one < a rebase 5", "N one < b rebase 8"],
        ),
        // It has a link itself.
        (
            &["a one agent", "T one agent"],
            picked,
            &["N one < T amend 6"],
        ),
        (
            &["a one agent", "T two agent"],
            picked,
            &["N one < a rebase 5", "N two < T amend 6"],
        ),
        // A pair of the new commit names the origin already, and what it says stands.
        (
            &["a one agent"],
            &["a>T amend 5", "T>N amend 6", "a>N rebase 7"],
            &["N one < a rebase 7"],
        ),
        // Two ways to one, and one way twice.
        (
            &["a one agent"],
            &[
                "a>T rebase 6",
                "a>U rebase 5",
                "a>U amend 8",
                "T>N amend 7",
                "U>N amend 7",
            ],
            &["N one < a amend 8", "N one < a rebase 5"],
        ),
        // `B` is gone and is no commit of a squash. It is known better than `T`, and less than one that is there.
        (
            &["a one agent"],
            &["a>B amend 4", "B>T rebase 5", "T>N amend 6"],
            &["N one < B rebase 5"],
        ),
        (
            both,
            &["a>B amend 4", "B>T rebase 5", "T>N amend 6", "b>N rebase 7"],
            &["N one < b rebase 7"],
        ),
        // The session was withdrawn on the way, or from the new commit.
        (&["a one agent", "T one void"], picked, &[]),
        (
            &["a one agent", "b one agent", "T one void"],
            picked,
            &["N one < b rebase 7"],
        ),
        (&["a one agent", "N one void"], picked, &[]),
        // Somebody linked the new commit again, and that link is all it gets.
        (&["a one agent", "N one again"], picked, &[]),
        // Around in a circle, also through the new commit.
        (
            &["a one agent"],
            &["a>T rebase 5", "T>U amend 6", "U>T amend 6", "U>N amend 7"],
            &["N one < a rebase 5"],
        ),
        (
            &["N one agent"],
            &["N>T amend 5", "T>N amend 6"],
            &["N one < T amend 6"],
        ),
    ];
    for (records, replaced, expected) in cases {
        let ledger = ledger(records);
        let copied = copies_through(replaced, &ledger, &Sessions::new(), "BTU", "TU");
        assert_eq!(said(&copied), expected, "{records:?} {replaced:?}");
    }
    // An earlier batch gave the session, and says no more of it.
    let passed = Sessions::from([(id('T'), BTreeSet::from([key(ONE)]))]);
    let copied = copies_through(&["T>N amend 6"], &Ledger::new(), &passed, "T", "T");
    assert_eq!(said(&copied), ["N one < T amend 6"]);
    // It was withdrawn from `T` after that, so `T` does not have it from `a`.
    let ledger = ledger(&["a one agent", "T one void"]);
    let copied = copies_through(&["a>T rebase 5", "T>N amend 6"], &ledger, &passed, "T", "T");
    assert_eq!(said(&copied), ["N one < T amend 6"]);
}

// REQ-LINEAGE-001, REQ-NFR-007: beside a link that a newer version wrote, those that this one can read are copied.
#[test]
fn a_link_that_cannot_be_read_holds_up_no_other() {
    let old = id('a');
    let bytes = format!("{{\"commit\":\"{}\",\"t\":\"link\",\"v\":9}}", old.as_str());
    let of_newer = format!(
        "links/{}/{}/{}",
        &old.as_str()[..2],
        old.as_str(),
        hex_digest(bytes.as_bytes())
    );
    let known = ledger(&["a one agent"]);
    let files = known.files().chain([(of_newer.as_str(), bytes.as_bytes())]);
    let leaves = files.map(|(path, bytes)| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    });
    let mixed = Ledger::read(leaves).unwrap();
    assert!(mixed.has_unknown_format_of_commit(&old));
    let copied = copies(&["a>A amend 5"], &mixed, &Sessions::new(), "");
    assert_eq!(said(&copied), ["A one < a amend 5"]);
}

// REQ-LINEAGE-001: what goes to a commit that is not there is told, and a later batch goes on from it.
#[test]
fn what_a_commit_that_is_gone_would_have_is_passed_on() {
    let ledger = ledger(&["a one agent", "D one void"]);
    let first = copies(&["a>B amend 5"], &ledger, &Sessions::new(), "B");
    assert!(first.links.is_empty());
    let sessions = BTreeSet::from([key(ONE)]);
    assert_eq!(first.passed, Sessions::from([(id('B'), sessions)]));
    let replaced = &["B>C amend 6", "B>D amend 6"];
    let second = copies(replaced, &ledger, &first.passed, "");
    assert_eq!(said(&second), ["C one < B amend 6"]);
    assert!(second.passed.is_empty());
}

// REQ-LINEAGE-001: as many pairs as four events have, as one chain in the worst order, and as a rebase.
#[test]
fn a_thousand_pairs_are_copied() {
    let ids: Vec<CommitId> = (0..=1000).map(|n| commit_id('d', n)).collect();
    let mut ledger = Ledger::new();
    ledger.insert(link_of(ids[0].clone(), ONE, LinkKind::Agent, None));
    let here = ids.iter().cloned().collect();
    let replaced = |old, new| Replaced {
        old,
        new,
        how: How::Rebase,
        at: time(5),
    };
    let chain = ids
        .windows(2)
        .rev()
        .map(|pair| replaced(&pair[0], &pair[1]));
    let copied = copy_links(chain, &ledger, &Sessions::new(), &here, &BTreeSet::new()).unwrap();
    assert_eq!(copied.links.len(), 1000);
    let of = |link: &Link| (link.origin().cloned(), link.commit().clone());
    let found: BTreeSet<_> = copied.links.iter().map(of).collect();
    let pairs = ids.windows(2);
    assert!(
        found
            .into_iter()
            .eq(pairs.map(|pair| (Some(pair[0].clone()), pair[1].clone())))
    );

    for old in &ids {
        ledger.insert(link_of(old.clone(), TWO, LinkKind::Agent, None));
    }
    let news: Vec<CommitId> = (0..1000).map(|n| commit_id('e', n)).collect();
    let here = news.iter().cloned().collect();
    let rebase = ids.iter().zip(&news).map(|(old, new)| replaced(old, new));
    let copied = copy_links(rebase, &ledger, &Sessions::new(), &here, &BTreeSet::new()).unwrap();
    assert_eq!(copied.links.len(), 1001);
}

/// A few replacements among ten commits, the ledger, and the commits that are there.
type Input = (
    Vec<(CommitId, CommitId, How, u64)>,
    Vec<Record>,
    BTreeSet<CommitId>,
);

fn some(rng: &mut Rng, size: usize) -> Input {
    let commits: Vec<CommitId> = "abcdefghij".chars().map(id).collect();
    let mut pair = || {
        let how = *rng.pick(&[How::Amend, How::Rebase]);
        let (old, new) = (rng.pick(&commits).clone(), rng.pick(&commits).clone());
        (old, new, how, 1 + rng.below(9) as u64)
    };
    let pairs = (0..size).map(|_| pair()).collect();
    let mut records = Vec::new();
    for _ in 0..size {
        let commit = rng.pick(&commits).clone();
        let session = *rng.pick(&[ONE, TWO, "codex:three"]);
        records.push(match rng.below(5) {
            0 => {
                let void = Void::new(commit, key(session), time(2));
                Record::new(record::Body::Void(void)).unwrap()
            }
            1 => link_of(commit, session, LinkKind::Manual, None),
            _ => link_of(commit, session, LinkKind::Agent, None),
        });
    }
    let here = commits.iter().filter(|_| rng.below(4) > 0).cloned();
    let here = here.collect();
    (pairs, records, here)
}

// REQ-LINEAGE-001: the order of the replacements says nothing, and what comes out is one step of the pairs: each link
// goes along one of them, and nothing that a commit has stays behind.
#[test]
fn the_order_of_the_replacements_does_not_matter() {
    check(
        3000,
        14,
        |rng, size| (some(rng, size), rng.next()),
        |((pairs, records, here), seed)| {
            let mut ledger = Ledger::new();
            for record in records {
                ledger.insert(record.clone());
            }
            let of = |pairs: &[(CommitId, CommitId, How, u64)]| {
                let replaced = pairs.iter().map(|(old, new, how, at)| Replaced {
                    old,
                    new,
                    how: *how,
                    at: time(*at),
                });
                copy_links(replaced, &ledger, &Sessions::new(), here, &BTreeSet::new()).unwrap()
            };
            let copied = of(pairs);
            let mut mixed = pairs.clone();
            let mut rng = Rng::new(*seed);
            for last in (1..mixed.len()).rev() {
                mixed.swap(last, rng.below(last + 1));
            }
            let has = |commit: &CommitId, session: &SessionKey| {
                let is_in = |link: &Link| link.commit() == commit && link.session() == session;
                let passed = copied.passed.get(commit);
                !ledger.pair(commit, session).links().is_empty()
                    || copied.links.iter().any(is_in)
                    || passed.is_some_and(|passed| passed.contains(session))
            };
            let is_step = copied.links.iter().all(|link| {
                let origin = link.origin().unwrap();
                let pair = |(old, new, ..): &(CommitId, CommitId, How, u64)| {
                    old == origin && new == link.commit()
                };
                pairs.iter().any(pair)
                    && has(origin, link.session())
                    && here.contains(link.commit())
            });
            let is_whole =
                pairs
                    .iter()
                    .filter(|(old, new, ..)| old != new)
                    .all(|(old, new, ..)| {
                        [ONE, TWO, "codex:three"].map(key).iter().all(|session| {
                            let is_void = ledger.pair(new, session).voids() > 0;
                            !has(old, session) || is_void || has(new, session)
                        })
                    });
            of(&mixed) == copied && is_step && is_whole
        },
    );
}

fn rewrite(at: u64, how: How, pairs: &[(char, char)]) -> Body {
    let pairs = pairs
        .iter()
        .map(|(old, new)| (id(*old), id(*new)))
        .collect();
    Body::Rewrite(Rewrite {
        at: time(at),
        worktree: path(HERE),
        how,
        pairs: Pairs::new(pairs).unwrap(),
    })
}

/// A world with these links and these commits, none of which changed a file.
fn world(words: &[&str], here: &str) -> World {
    let mut world = World::new(200);
    world.ledger = ledger(words);
    for commit in here.chars() {
        world.made(&id(commit), 100, &[]);
    }
    world
}

/// The links that count for a commit, as the session and the kind, and the origin when there is one.
fn links(world: &World, commit: char) -> Vec<String> {
    let pairs = world.ledger.pairs_of_commit(&id(commit));
    let mut links: Vec<String> = Vec::new();
    for pair in &pairs {
        let session = pair.session().as_str().trim_start_matches("claude-code:");
        for link in pair.links() {
            let origin = link.origin().map(|id| format!(" {}", letter(id)));
            let kind = link.kind().as_str();
            links.push(format!("{session} {kind}{}", origin.unwrap_or_default()));
        }
    }
    links.sort();
    links
}

const AMEND: How = How::Amend;
const REBASE: How = How::Rebase;

// REQ-LINEAGE-001, REQ-CAPTURE-009: the event is done when the links are in the ledger, and a second one adds nothing.
#[test]
fn an_event_gives_its_links_and_is_done() {
    let mut world = world(&["a one agent", "b two manual"], "AB");
    world.add(1, rewrite(150, REBASE, &[('a', 'A'), ('b', 'B')]));
    world.drain();
    assert_eq!(links(&world, 'A'), ["one rewritten a"]);
    assert_eq!(links(&world, 'B'), ["two rewritten b"]);
    assert!(world.queue.is_empty() && world.log.is_empty());
    let before = world.ledger.clone();
    world.add(1, rewrite(160, REBASE, &[('a', 'A'), ('b', 'B')]));
    world.drain();
    assert_eq!(world.ledger, before);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001 (FORMATS section 6): the commits of a round are decided first. A session committed `a` and amended it:
// the new commit has a link of its own and the one of the old commit. A split gives each of its parts what its event
// says, and the last one the links of the old commit as well.
#[test]
fn a_new_commit_has_its_own_links_too() {
    let mut world = World::new(200);
    world.write(
        ONE,
        &(header(ONE, None) + &edit(90, "src/a.rs") + &moment(170)),
    );
    world.add(1, Body::Session(session(180, ONE, Phase::End)));
    world.ledger = ledger(&["a two agent"]);
    for (n, new) in [(3, 'A'), (4, 'B')] {
        world.made(&id(new), 101, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(101, &id(new), &[])));
    }
    world.add(5, rewrite(102, REBASE, &[('a', 'B')]));
    // The links that this round makes are copied too, whatever the names of the events are.
    world.made(&id('C'), 103, &[]);
    world.add(2, rewrite(104, AMEND, &[('B', 'C')]));
    world.drain();
    assert_eq!(links(&world, 'A'), ["one assisted"]);
    assert_eq!(links(&world, 'B'), ["one assisted", "two rewritten a"]);
    assert_eq!(links(&world, 'C'), ["one rewritten B", "two rewritten B"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): in the middle of a rebase the event waits, and so does one
// that leads on from it, wherever that was made.
#[test]
fn an_event_waits_while_its_worktree_is_busy() {
    let mut world = world(&["a one agent"], "BC");
    world.commits.get_mut(&id('B')).unwrap().standing = Standing::Busy;
    world.add(1, rewrite(150, REBASE, &[('a', 'B')]));
    world.add(2, rewrite(151, AMEND, &[('B', 'C')]));
    let rounds = world.drain();
    assert_eq!(rounds.len(), 1);
    assert_eq!(rounds[0].kept, [name(1), name(2)]);
    assert!(world.log.is_empty() && links(&world, 'C').is_empty());
    world.commits.get_mut(&id('B')).unwrap().standing = Standing::Here;
    world.drain();
    assert_eq!(links(&world, 'C'), ["one rewritten B"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001: the ledger is asked about both commits of each pair, and Git about the new ones.
#[test]
fn a_round_asks_for_both_commits_of_a_pair() {
    let event = rewrite(150, REBASE, &[('a', 'A'), ('b', 'B')]);
    let begun = begin(Opening {
        files: vec![file(name(1), bytes(event.clone()))],
        carried: Carried::default(),
        others: BTreeSet::new(),
        replaced: Replacements::default(),
        news: BTreeSet::new(),
        tried: Ok(Parsed::Known(Tried::new())),
        now: time(200),
        is_paused: false,
        worktrees: vec![path(HERE)],
    });
    assert_eq!(begun.states(), States::Of(BTreeSet::new()));
    let captured = begun.answer(BTreeMap::new()).answer(BTreeMap::new());
    let all = ['a', 'A', 'b', 'B'].map(id);
    assert_eq!(captured.commits(), all.iter().collect());
    let ledger = Ledger::new();
    let sorted = captured.answer(&ledger);
    let asked = sorted.rewrites();
    let asked = asked.map(|(name, rewrite)| (name, Body::Rewrite(rewrite.clone())));
    assert!(asked.eq([(name(1), event)]));
}

// REQ-CAPTURE-008: nothing is lost when Git cannot be asked or the store cannot be written, and the third failure sets
// the event aside.
#[test]
fn an_event_that_fails_stays() {
    for is_git in [true, false] {
        let mut world = world(&["a one agent"], "BC");
        world.add(1, rewrite(150, AMEND, &[('a', 'B')]));
        world.add(2, rewrite(151, AMEND, &[('B', 'C')]));
        let standing = if is_git {
            Standing::Failed(Fault::Git)
        } else {
            Standing::Here
        };
        world.commits.get_mut(&id('B')).unwrap().standing = standing;
        world.store_fails = !is_git;
        world.drain();
        assert!(world.has_event(1) && world.has_event(2), "{is_git}");
        assert!(!world.log.is_empty());
        let mut later = world.clone();
        later.store_fails = false;
        later.commits.get_mut(&id('B')).unwrap().standing = Standing::Here;
        later.drain();
        assert_eq!(links(&later, 'C'), ["one rewritten B"], "{is_git}");
        assert!(later.queue.is_empty());
        world.drain();
        world.drain();
        assert!(world.set_aside.contains(&name(1).to_string()), "{is_git}");
    }
}

// REQ-CAPTURE-008: an event with nothing to copy needs no store.
#[test]
fn an_event_without_links_is_done_when_the_store_cannot_be_written() {
    let mut world = world(&[], "B");
    world.store_fails = true;
    world.add(1, rewrite(150, AMEND, &[('a', 'B')]));
    world.drain();
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-LINEAGE-001: two quick amends. The drain of the first event finds its new commit gone, because Git has moved on and
// has not told of the second amend yet.
#[test]
fn a_commit_that_was_just_replaced_is_waited_for() {
    let mut world = world(&["a one agent"], "C");
    world.add(1, rewrite(190, AMEND, &[('a', 'B')]));
    let rounds = world.drain();
    assert_eq!((rounds.len(), &rounds[0].kept), (1, &vec![name(1)]));
    let mut other = world.clone();
    world.add(2, rewrite(191, AMEND, &[('B', 'C')]));
    world.drain();
    assert_eq!(links(&world, 'C'), ["one rewritten B"]);
    assert!(links(&world, 'B').is_empty() && world.queue.is_empty());
    // After a minute nobody will tell of it any more.
    other.now = 250;
    other.drain();
    assert!(other.has_event(1));
    other.now = 251;
    other.drain();
    assert!(other.queue.is_empty() && other.log.is_empty());
    // Without links there is nothing to wait for.
    let mut none = self::world(&[], "C");
    none.add(1, rewrite(190, AMEND, &[('a', 'B')]));
    none.drain();
    assert!(none.queue.is_empty());
}

// REQ-LINEAGE-001: a chain through two commits that are gone, whose last event has to wait. The whole chain waits with it,
// because only the events know what goes along it.
#[test]
fn what_leads_to_an_event_that_waits_stays_too() {
    let mut world = world(&["a one agent", "x two agent"], "DX");
    world.now = 200 + DAY;
    world.commits.get_mut(&id('D')).unwrap().standing = Standing::Busy;
    world.add(1, rewrite(100, AMEND, &[('a', 'B')]));
    world.add(2, rewrite(101, AMEND, &[('B', 'C')]));
    world.add(3, rewrite(102, REBASE, &[('C', 'D')]));
    world.add(4, rewrite(103, REBASE, &[('x', 'X')]));
    // It leads to nothing, so its links are of no use.
    world.add(5, rewrite(104, REBASE, &[('x', 'Y')]));
    world.drain();
    assert_eq!(
        [1, 2, 3, 4, 5].map(|n| world.has_event(n)),
        [true, true, true, false, false]
    );
    world.commits.get_mut(&id('D')).unwrap().standing = Standing::Here;
    world.drain();
    assert_eq!(links(&world, 'D'), ["one rewritten C"]);
    assert!(world.queue.is_empty());
}

/// A world in which `ONE` made these commits at 101 and has a transcript that stops before that. Their events, from 11 on,
/// wait for it, and then somebody replaces the commits, so that no ref reaches them.
fn replaced_before_decided(olds: &str) -> World {
    let mut world = World::new(102);
    world.add(1, Body::Session(session(50, ONE, Phase::Start)));
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    for (n, old) in (11..).zip(olds.chars()) {
        world.made(&id(old), 101, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(101, &id(old), &[])));
    }
    world.drain();
    assert!(world.links().is_empty());
    for (n, old) in (11..).zip(olds.chars()) {
        assert!(world.has_event(n) && world.tried().is_decided(&name(n)));
        stands(&mut world, old, Standing::Unreached);
    }
    world
}

fn stands(world: &mut World, commit: char, standing: Standing) {
    world.commits.get_mut(&id(commit)).unwrap().standing = standing;
}

/// The transcript has the edit of the file now, and goes on after the commits.
fn tell_the_rest(world: &mut World) {
    world.now = 200;
    let text = header(ONE, None) + &edit(90, "src/a.rs") + &moment(150);
    world.write(ONE, &text);
    world.add(90, Body::Session(session(160, ONE, Phase::Stop)));
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): the rewrite arrives after a drain saw that nothing reached the old commit.
// Its event still waits for a transcript. Only the note of when it lost its ref goes away.
#[test]
fn a_rewrite_ends_the_minute_of_its_old_commit() {
    let mut world = replaced_before_decided("a");
    let notes = [(name(11), time(102))].into();
    world.tried = world.tried().with_unreached(notes).encode().unwrap();
    world.made(&id('A'), 102, &[]);
    world.add(20, rewrite(102, REBASE, &[('a', 'A')]));
    world.drain();
    assert!(world.has_event(11) && world.tried().is_decided(&name(11)));
    assert!(!world.tried().unreached().contains_key(&name(11)));
    tell_the_rest(&mut world);
    world.drain();
    assert_eq!(links(&world, 'A'), ["one rewritten a"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D56): the commit waits for its transcript when somebody
// else amends or rebases it. What is known of it is copied at once, and the link that is found later follows.
#[test]
fn the_links_of_a_commit_that_is_decided_later_follow() {
    for how in [AMEND, REBASE] {
        let mut world = replaced_before_decided("ab");
        world.ledger = ledger(&["a two manual"]);
        for new in ['A', 'B'] {
            world.made(&id(new), 102, &[]);
        }
        world.add(20, rewrite(102, how, &[('a', 'A'), ('b', 'B')]));
        // The second time it is long after the minute in which a commit can be replaced once more.
        for now in [103, 190] {
            world.now = now;
            world.drain();
            assert_eq!(links(&world, 'A'), ["two rewritten a"]);
            assert!([11, 12, 20].iter().all(|n| world.has_event(*n)), "{now}");
        }
        tell_the_rest(&mut world);
        world.drain();
        assert_eq!(links(&world, 'A'), ["one rewritten a", "two rewritten a"]);
        assert_eq!(links(&world, 'B'), ["one rewritten b"]);
        assert_eq!(links(&world, 'b'), ["one assisted"]);
        assert!(world.queue.is_empty() && world.log.is_empty());
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): nobody had looked at the commit when it was amended, twice.
#[test]
fn a_commit_is_decided_after_it_was_replaced() {
    let mut world = World::new(200);
    let text = header(ONE, None) + &edit(90, "src/a.rs") + &moment(150);
    world.write(ONE, &text);
    world.add(1, Body::Session(session(160, ONE, Phase::End)));
    world.made(&id('a'), 101, &["src/a.rs"]);
    stands(&mut world, 'a', Standing::Unreached);
    world.add(2, Body::Commit(commit(101, &id('a'), &[])));
    world.add(3, rewrite(102, AMEND, &[('a', 'B')]));
    world.add(4, rewrite(103, AMEND, &[('B', 'C')]));
    world.made(&id('C'), 103, &[]);
    world.drain();
    assert_eq!(links(&world, 'C'), ["one rewritten B"]);
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: the same when the round has no place for the rewrite, and when the shell gives only its
// old commits.
#[test]
fn a_commit_is_decided_before_its_rewrite_has_a_place() {
    for is_given in [true, false] {
        let mut world = replaced_before_decided("a");
        world.made(&id('A'), 102, &[]);
        let last = rewrite(102, REBASE, &[('a', 'A')]);
        if is_given {
            for n in 0..(MAX_PAIRS / 250) as u64 {
                world.add(100 + n, rewrite(102, REBASE, &[('x', 'y'); 250]));
            }
            world.add(200, last);
        } else {
            let files = [file(name(200), bytes(last))];
            world.replaced = batch(files, &Carried::default()).replaced;
        }
        tell_the_rest(&mut world);
        let first = world.round(Carried::default());
        assert_eq!(first.more, is_given);
        assert!(!world.has_event(11));
        assert_eq!(links(&world, 'a'), ["one assisted"]);
        if is_given {
            assert!(world.has_event(200) && links(&world, 'A').is_empty());
            world.now = 300;
            world.drain();
            assert_eq!(links(&world, 'A'), ["one rewritten a"]);
            assert!(world.queue.is_empty());
        }
    }
}

/// What Git writes in the reflog for a commit that it makes on the way to a squash, and for one that somebody made.
const FIXUP: &str = "rebase (fixup): one";
const COMMIT: &str = "commit: one";
const AMENDED: &str = "commit (amend): one";
const PICK: &str = "rebase (pick): one";
const FINISH: &str = "rebase (finish): returning to refs/heads/main";

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): what Git reports of a squash of two to five commits that
// wait for their transcript. The new commit has them as origins, and no commit that nobody saw. When an agent runs the rebase
// its marker is with the events of the temporary commits as well, and the new commit has a link of its own. On another base Git
// makes the first commit again before that, and no pair says so.
#[test]
fn a_squash_has_no_temporary_origin() {
    // The commits, and what Git makes of them one after the other.
    let cases = [
        ("ab", "aN"),
        ("abc", "aTN"),
        ("abcd", "aTUN"),
        ("abcde", "aTUVN"),
        ("ab", "TN"),
        ("abc", "TUN"),
        ("abcde", "TUVWN"),
    ];
    for (olds, chain) in cases {
        for markers in [&[][..], &[ONE]] {
            let mut world = replaced_before_decided(olds);
            for (n, new) in (20..).zip(chain.chars().filter(char::is_ascii_uppercase)) {
                world.made(&id(new), 102, &[]);
                stands(&mut world, new, Standing::Unreached);
                world.moves(HERE, &id(new), FIXUP);
                world.add(n, Body::Commit(commit(102, &id(new), markers)));
            }
            for (n, (old, new)) in (30..).zip(chain.chars().zip(chain.chars().skip(1))) {
                world.add(n, rewrite(102, AMEND, &[(old, new)]));
            }
            stands(&mut world, 'N', Standing::Here);
            let pairs: Vec<(char, char)> = olds.chars().map(|old| (old, 'N')).collect();
            world.add(40, rewrite(102, REBASE, &pairs));
            // Once before the transcript has grown, and once after.
            world.now = 103;
            world.drain();
            tell_the_rest(&mut world);
            world.drain();
            let mut expected: Vec<String> = olds
                .chars()
                .map(|old| format!("one rewritten {old}"))
                .collect();
            if !markers.is_empty() {
                expected.insert(0, "one agent".to_string());
            }
            assert_eq!(links(&world, 'N'), expected, "{olds} {chain} {markers:?}");
            assert_eq!(links(&world, 'a'), ["one assisted"]);
            assert!(world.queue.is_empty() && world.log.is_empty());
        }
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): each part of the rule for a commit that nothing reaches. It is a temporary one of
// a squash only when amends lead from it to what a rebase made, the rebase does not name it or one on the way, nothing reaches
// one on the way, and Git's own rebase wrote each. The event is that of `a`. Whatever the rule says, `a` is decided when no
// other commit brings the session, unless a pair of it is gone, which nothing can follow any more.
#[test]
fn a_replaced_commit_is_left_out_only_in_a_squash() {
    type Pairs<'a> = &'a [(How, char, char)];
    type Entries<'a> = &'a [(&'a str, char, &'a str)];
    const OF_GIT: Entries<'_> = &[(HERE, 'a', FIXUP), (HERE, 'T', FIXUP), (HERE, 'N', FIXUP)];
    const PAIR: Pairs<'_> = &[(AMEND, 'a', 'N'), (REBASE, 'b', 'N')];
    const CHAIN: Pairs<'_> = &[(AMEND, 'a', 'T'), (AMEND, 'T', 'N'), (REBASE, 'b', 'N')];
    // The pairs, the reflogs, the commits that a branch holds, and whether `a` is decided although `b` has the session too.
    let cases: [(Pairs<'_>, Entries<'_>, &str, bool); 27] = [
        (&[(AMEND, 'a', 'N')], OF_GIT, "", true),
        (&[(REBASE, 'a', 'N')], OF_GIT, "", true),
        (PAIR, OF_GIT, "", false),
        (&[(AMEND, 'a', 'N'), (REBASE, 'a', 'N')], OF_GIT, "", true),
        (&[(AMEND, 'a', 'N'), (REBASE, 'b', 'M')], OF_GIT, "", true),
        (&[(AMEND, 'a', 'N'), (REBASE, 'N', 'M')], OF_GIT, "", true),
        (CHAIN, OF_GIT, "", false),
        (
            &[
                (AMEND, 'a', 'f'),
                (AMEND, 'f', 'N'),
                (REBASE, 'f', 'N'),
                (REBASE, 'b', 'N'),
            ],
            &[(HERE, 'a', FIXUP), (HERE, 'f', FIXUP)],
            "",
            true,
        ),
        // The rebase left `a` as it was, and then Git amended it. A pair of a commit with itself names it like any other.
        (
            &[(AMEND, 'a', 'N'), (REBASE, 'a', 'a'), (REBASE, 'b', 'N')],
            OF_GIT,
            "",
            true,
        ),
        // It leads nowhere, so no amend before it is one of a squash.
        (&[(AMEND, 'a', 'N'), (REBASE, 'N', 'N')], OF_GIT, "", true),
        // Whether the new commit is still there says nothing.
        (PAIR, OF_GIT, "N", false),
        // Somebody amended `a` on a branch, and then another branch was rebased onto that, where its one commit became empty; or
        // somebody made `a` at an `edit` stop, and somebody amended it there. The pairs are those of a squash. The commit is real,
        // so it is decided.
        (PAIR, &[(HERE, 'a', COMMIT)], "", true),
        (PAIR, &[(HERE, 'a', AMENDED)], "", true),
        // One entry that says so is enough, wherever it stands.
        (PAIR, &[(HERE, 'a', COMMIT), (HERE, 'a', FIXUP)], "", true),
        (PAIR, &[(HERE, 'a', FIXUP), (HERE, 'a', COMMIT)], "", true),
        // Whatever else says that `HEAD` stood on it does too: that is where somebody can amend it after the rebase.
        (PAIR, &[(HERE, 'a', PICK), (HERE, 'a', FINISH)], "", true),
        (PAIR, &[(HERE, 'a', FINISH), (HERE, 'a', PICK)], "", true),
        // A known limit: a `reset` line of the rebase's own list went back to it (`label x`, `reset <base>`, `reset x`). It is a
        // temporary commit all the same, and becomes an origin that nobody saw.
        (
            PAIR,
            &[(HERE, 'a', "rebase (reset): 'x'"), (HERE, 'a', FIXUP)],
            "",
            true,
        ),
        // Two steps came to it.
        (PAIR, &[(HERE, 'a', PICK), (HERE, 'a', FIXUP)], "", false),
        // Nothing is known of it: no reflog, no entry, or only one that is no step.
        (PAIR, &[], "", true),
        (PAIR, &[(HERE, 'N', FIXUP)], "", true),
        (PAIR, &[(HERE, 'a', "rebase (continue): one")], "", true),
        // The rebase of another worktree has nothing to do with it.
        (PAIR, &[("/work/other", 'a', FIXUP)], "", true),
        // One on the way is real, so what leads to it is no temporary commit of the squash: somebody made it, or a branch holds it.
        (CHAIN, &[(HERE, 'a', FIXUP), (HERE, 'T', COMMIT)], "", true),
        (CHAIN, OF_GIT, "T", true),
        // No history has a circle, and an event can say anything.
        (&[(AMEND, 'a', 'T'), (AMEND, 'T', 'a')], OF_GIT, "", true),
        (
            &[
                (AMEND, 'a', 'T'),
                (AMEND, 'T', 'a'),
                (AMEND, 'T', 'N'),
                (AMEND, 'N', 'T'),
                (REBASE, 'b', 'N'),
            ],
            OF_GIT,
            "N",
            false,
        ),
    ];
    for (pairs, entries, held, is_decided) in cases {
        // All in one round, or the first rewrite was handled and is gone when the event of the commit comes.
        for (is_later, is_brought) in [(false, true), (true, true), (false, false), (true, false)] {
            let what = format!("{pairs:?} {entries:?} {held} {is_later} {is_brought}");
            let mut world = replaced_before_decided("a");
            if is_brought {
                world.ledger = ledger(&["b one agent"]);
            }
            for new in ['M', 'N', 'T'] {
                world.made(&id(new), 102, &[]);
                if new != 'M' && !held.contains(new) {
                    stands(&mut world, new, Standing::Unreached);
                }
            }
            for (worktree, commit, message) in entries {
                world.moves(worktree, &id(*commit), message);
            }
            let mut carried = Carried::default();
            let event = world.queue.remove(&name(11).to_string()).unwrap();
            for (n, (how, old, new)) in (30..).zip(pairs) {
                world.add(n, rewrite(102, *how, &[(*old, *new)]));
                if is_later && n == 30 {
                    carried = world.round(carried).carried;
                }
            }
            world.queue.insert(name(11).to_string(), event);
            tell_the_rest(&mut world);
            world.round(carried);
            let is_needed = !is_brought && !is_later;
            let expected: &[&str] = match is_decided || is_needed {
                true => &["one assisted"],
                false => &[],
            };
            assert_eq!(links(&world, 'a'), expected, "{what}");
            assert!(!world.has_event(11), "{what}");
        }
    }
}

// REQ-LINEAGE-001, REQ-NFR-004 (ARCHITECTURE section 5.4): a temporary commit waits for the transcript, and the commit of which
// the rebase tells was decided long before. The pair of the rebase waits as well, because without it nothing would tell the
// temporary commit apart, and it costs no question. In the end the temporary commit is no origin, and has no link.
#[test]
fn a_rebase_waits_with_a_temporary_commit() {
    let mut world = replaced_before_decided("a");
    world.ledger = ledger(&["b one agent"]);
    world.moves(HERE, &id('a'), FIXUP);
    world.made(&id('N'), 102, &[]);
    world.add(30, rewrite(102, AMEND, &[('a', 'N')]));
    world.add(31, rewrite(102, REBASE, &[('b', 'N')]));
    world.now = 300;
    world.drain();
    assert_eq!(links(&world, 'N'), ["one rewritten b"]);
    assert!([11, 30, 31].iter().all(|n| world.has_event(*n)));
    world.git = 0;
    world.drain();
    assert_eq!(world.git, 0);
    tell_the_rest(&mut world);
    world.now = 300;
    world.drain();
    assert_eq!(links(&world, 'N'), ["one rewritten b"]);
    assert!(links(&world, 'a').is_empty());
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.4): the same when the event of the temporary commit cannot be handled
// for a while. What the pair of the rebase brings is copied at once.
#[test]
fn a_rebase_waits_with_a_temporary_commit_that_cannot_be_decided() {
    for what in ["failed", "busy", "paused"] {
        let mut world = replaced_before_decided("a");
        world.ledger = ledger(&["b one agent"]);
        world.moves(HERE, &id('a'), FIXUP);
        world.made(&id('N'), 102, &[]);
        world.add(30, rewrite(102, AMEND, &[('a', 'N')]));
        world.add(31, rewrite(102, REBASE, &[('b', 'N')]));
        tell_the_rest(&mut world);
        match what {
            "failed" => stands(&mut world, 'a', Standing::Failed(Fault::Git)),
            "busy" => stands(&mut world, 'a', Standing::Busy),
            _ => world.is_paused = true,
        }
        world.drain();
        assert_eq!(links(&world, 'N'), ["one rewritten b"], "{what}");
        assert!([11, 30, 31].iter().all(|n| world.has_event(*n)), "{what}");
        world.is_paused = false;
        stands(&mut world, 'a', Standing::Unreached);
        world.now = 300;
        world.drain();
        assert_eq!(links(&world, 'N'), ["one rewritten b"], "{what}");
        assert!(links(&world, 'a').is_empty(), "{what}");
        assert!(world.queue.is_empty(), "{what}");
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): of temporary commits that all have the session, and that nothing
// else brings it from, the last one is recorded, and only for the session that is missing.
#[test]
fn only_what_is_missing_is_taken_from_temporary_commits() {
    let mut world = replaced_before_decided("a");
    world.ledger = ledger(&["b two agent"]);
    for one in ['T', 'N'] {
        world.made(&id(one), 101, &["src/a.rs"]);
    }
    stands(&mut world, 'T', Standing::Unreached);
    world.write(TWO, &(header(TWO, None) + &moment(150)));
    world.add(12, Body::Commit(commit(101, &id('T'), &[TWO])));
    for one in ['a', 'T'] {
        world.moves(HERE, &id(one), FIXUP);
    }
    world.add(30, rewrite(102, AMEND, &[('a', 'T')]));
    world.add(31, rewrite(102, AMEND, &[('T', 'N')]));
    world.add(32, rewrite(102, REBASE, &[('b', 'N')]));
    // It is open, so only a link is a reason to capture it.
    world.add(91, Body::Session(session(100, TWO, Phase::Start)));
    tell_the_rest(&mut world);
    world.drain();
    assert_eq!(links(&world, 'N'), ["one rewritten T", "two rewritten b"]);
    assert_eq!(links(&world, 'T'), ["one assisted"]);
    assert!(links(&world, 'a').is_empty());
    // Both sessions are captured, also the one that the temporary commit is not linked to.
    assert!(
        [ONE, TWO]
            .iter()
            .all(|one| world.trees.contains_key(&key(one)))
    );
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): `pick a`, `exec true`, `fixup b` onto another base. Both are origins of the new
// commit. When a branch holds the commit on the way, somebody saw it, and it is one instead of `a`.
#[test]
fn a_drain_names_what_led_to_a_temporary_commit() {
    for is_held in [false, true] {
        let mut world = world(&["a one agent", "b one agent"], "TN");
        if !is_held {
            stands(&mut world, 'T', Standing::Unreached);
        }
        world.add(30, rewrite(102, AMEND, &[('T', 'N')]));
        world.add(31, rewrite(102, REBASE, &[('a', 'T'), ('b', 'N')]));
        world.drain();
        let expected = match is_held {
            false => ["one rewritten a", "one rewritten b"],
            true => ["one rewritten T", "one rewritten b"],
        };
        assert_eq!(links(&world, 'N'), expected);
        assert!(world.queue.is_empty());
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): a branch holds `U`, so the commits that Git made on the way end there. `T` before it
// is only one that is gone, and `U` has the link from it and not from `a`.
#[test]
fn a_commit_before_one_that_a_branch_holds_is_an_origin() {
    let mut world = world(&["a one agent"], "TUN");
    stands(&mut world, 'T', Standing::Unreached);
    world.add(30, rewrite(102, AMEND, &[('T', 'U')]));
    world.add(31, rewrite(102, AMEND, &[('U', 'N')]));
    world.add(32, rewrite(102, REBASE, &[('a', 'T'), ('b', 'N')]));
    world.drain();
    assert_eq!(links(&world, 'U'), ["one rewritten T"]);
    assert_eq!(links(&world, 'N'), ["one rewritten U"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): an earlier round of the drain gave the session to `M`, which is gone and
// leads to the new commit as well. So nothing is missing there without the temporary commit, and that one is no origin.
#[test]
fn what_an_earlier_round_passed_on_is_not_missing() {
    let mut world = replaced_before_decided("a");
    world.ledger = ledger(&["c one agent"]);
    world.moves(HERE, &id('a'), FIXUP);
    for new in ['M', 'N'] {
        world.made(&id(new), 102, &[]);
    }
    stands(&mut world, 'M', Standing::Gone);
    let event = world.queue.remove(&name(11).to_string()).unwrap();
    world.add(30, rewrite(102, AMEND, &[('c', 'M')]));
    let carried = world.round(Carried::default()).carried;
    assert!(links(&world, 'M').is_empty());
    world.queue.insert(name(11).to_string(), event);
    world.add(31, rewrite(102, AMEND, &[('a', 'N')]));
    world.add(32, rewrite(102, REBASE, &[('M', 'N')]));
    tell_the_rest(&mut world);
    world.round(carried);
    assert_eq!(links(&world, 'N'), ["one rewritten M"]);
    assert!(links(&world, 'a').is_empty());
    assert!(!world.has_event(11));
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.4): somebody amended a commit once more that looks like a temporary one,
// and the round cannot copy its links along that pair now: the pair has no place in the round, the shell gave only its old commit,
// Git cannot say how the new commit stands, or the pair was set aside. The commit is recorded, because nobody decides it again.
#[test]
fn a_temporary_commit_is_recorded_for_a_pair_that_is_not_at_hand() {
    for what in ["left", "given", "failed", "set aside"] {
        let mut world = replaced_before_decided("a");
        world.ledger = ledger(&["b one agent"]);
        world.moves(HERE, &id('a'), FIXUP);
        for new in ['M', 'N'] {
            world.made(&id(new), 102, &[]);
        }
        let event = world.queue.remove(&name(11).to_string()).unwrap();
        let other = rewrite(102, AMEND, &[('a', 'M')]);
        match what {
            "left" => {
                for n in 0..(MAX_PAIRS / 250) as u64 {
                    world.add(100 + n, rewrite(102, REBASE, &[('x', 'y'); 250]));
                }
                world.add(200, other);
            }
            "given" => {
                let files = [file(name(200), bytes(other))];
                world.replaced = batch(files, &Carried::default()).replaced;
            }
            _ => {
                stands(&mut world, 'M', Standing::Failed(Fault::Git));
                world.add(200, other);
            }
        }
        if what == "set aside" {
            world.drain();
            world.drain();
        }
        world.add(30, rewrite(102, AMEND, &[('a', 'N')]));
        world.add(31, rewrite(102, REBASE, &[('b', 'N')]));
        let mut carried = Carried::default();
        if what == "set aside" {
            carried = world.round(carried).carried;
            assert_eq!(world.set_aside, [name(200).to_string()]);
        }
        world.queue.insert(name(11).to_string(), event);
        tell_the_rest(&mut world);
        world.round(carried);
        assert_eq!(links(&world, 'a'), ["one assisted"], "{what}");
        assert!(!world.has_event(11), "{what}");
        if what == "given" {
            continue;
        }
        stands(&mut world, 'M', Standing::Here);
        let back = std::mem::take(&mut world.failed);
        world.queue.extend(back);
        world.now = 300;
        world.drain();
        assert_eq!(links(&world, 'M'), ["one rewritten a"], "{what}");
        assert!(world.queue.is_empty(), "{what}");
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE sections 5.1 and 5.4): the same when nothing reaches the new commit and no pair
// says yet what became of it. Git can still tell, and then the last commit has the session.
#[test]
fn a_temporary_commit_is_recorded_for_a_commit_that_git_has_just_replaced() {
    let mut world = replaced_before_decided("a");
    world.ledger = ledger(&["b one agent"]);
    world.moves(HERE, &id('a'), FIXUP);
    for new in ['M', 'N'] {
        world.made(&id(new), 102, &[]);
    }
    stands(&mut world, 'M', Standing::Unreached);
    world.add(30, rewrite(190, AMEND, &[('a', 'N')]));
    world.add(31, rewrite(190, REBASE, &[('b', 'N')]));
    world.add(32, rewrite(190, AMEND, &[('a', 'M')]));
    tell_the_rest(&mut world);
    world.drain();
    assert_eq!(links(&world, 'a'), ["one assisted"]);
    assert!(!world.has_event(11));
    world.made(&id('C'), 191, &[]);
    world.add(33, rewrite(191, AMEND, &[('M', 'C')]));
    world.drain();
    assert_eq!(links(&world, 'C'), ["one rewritten M"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): a branch holds a commit on the way to what a rebase made. It is real, so the commit
// before it is decided, and it has the link of that one.
#[test]
fn a_commit_that_a_branch_holds_passes_on_what_was_before_it() {
    let mut world = replaced_before_decided("a");
    for new in ['T', 'N'] {
        world.made(&id(new), 102, &[]);
        world.moves(HERE, &id(new), FIXUP);
    }
    world.moves(HERE, &id('a'), FIXUP);
    world.add(30, rewrite(102, AMEND, &[('a', 'T')]));
    world.add(31, rewrite(102, AMEND, &[('T', 'N')]));
    world.add(32, rewrite(102, REBASE, &[('b', 'N')]));
    tell_the_rest(&mut world);
    world.drain();
    assert_eq!(links(&world, 'a'), ["one assisted"]);
    assert_eq!(links(&world, 'T'), ["one rewritten a"]);
    assert_eq!(links(&world, 'N'), ["one rewritten T"]);
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-NFR-004 (ARCHITECTURE section 5.4): the reflog is read once for each worktree in which a commit was made that can be a
// temporary one, and for no other: not when a branch holds the commit, when its event waits without news or is not there, or
// when no rebase has to do with it.
#[test]
fn a_reflog_is_read_only_for_a_commit_that_can_be_temporary() {
    let squash: &[(How, char, char)] = &[(AMEND, 'a', 'N'), (REBASE, 'b', 'N')];
    let amended: &[(How, char, char)] = &[(AMEND, 'a', 'M'), (REBASE, 'b', 'N')];
    for (pairs, standing, has_news, expected) in [
        (squash, Standing::Unreached, true, &[HERE][..]),
        (squash, Standing::Unreached, false, &[]),
        (squash, Standing::Here, true, &[]),
        (squash, Standing::Gone, true, &[]),
        (squash, Standing::Busy, true, &[]),
        (squash, Standing::Failed(Fault::Git), true, &[]),
        (amended, Standing::Unreached, true, &[]),
    ] {
        let mut world = replaced_before_decided("ac");
        for new in ['M', 'N'] {
            world.made(&id(new), 102, &[]);
        }
        stands(&mut world, 'a', standing);
        for (n, (how, old, new)) in (30..).zip(pairs) {
            world.add(n, rewrite(102, *how, &[(*old, *new)]));
        }
        // A second one of the same worktree.
        world.add(40, rewrite(102, AMEND, &[('c', 'N')]));
        world.queue.remove(&name(12).to_string());
        if has_news {
            tell_the_rest(&mut world);
        }
        world.round(Carried::default());
        assert_eq!(
            world.read_reflogs, expected,
            "{pairs:?} {standing:?} {has_news}"
        );
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): a rebase that was aborted names no commit, and a pair of a commit with itself
// says nothing of what became of it. One that Git does not have cannot be decided, whoever names it. The stop of the session is
// news for a commit that Git has, so it is looked at and stays for a minute, because the pair of an amend can be a moment away.
#[test]
fn a_commit_that_nothing_replaced_is_dropped() {
    for (standing, pairs) in [
        (Standing::Unreached, &[][..]),
        (Standing::Unreached, &[('a', 'a')]),
        (Standing::Gone, &[('a', 'A')]),
    ] {
        let mut world = replaced_before_decided("a");
        stands(&mut world, 'a', standing);
        world.made(&id('A'), 102, &[]);
        if !pairs.is_empty() {
            world.add(20, rewrite(102, REBASE, pairs));
        }
        tell_the_rest(&mut world);
        world.drain();
        for (now, is_over) in [(200, false), (259, false), (260, true)] {
            world.now = now;
            world.drain();
            let is_kept = standing == Standing::Unreached && !is_over;
            assert_eq!(world.has_event(11), is_kept, "{now}");
        }
        assert!(world.links().is_empty(), "{:?}", world.links());
        assert!(world.queue.is_empty() && world.log.is_empty());
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: a rewrite waits while the event of its old commit cannot be handled: Git fails, a session
// of it has no room in the round, or its worktree is busy. Otherwise it would be done, and the link lost.
#[test]
fn a_rewrite_waits_while_its_old_commit_cannot_be_decided() {
    for what in ["failed", "postponed", "busy"] {
        let mut world = replaced_before_decided("a");
        world.made(&id('A'), 102, &[]);
        world.add(20, rewrite(102, REBASE, &[('a', 'A')]));
        tell_the_rest(&mut world);
        match what {
            "failed" => stands(&mut world, 'a', Standing::Failed(Fault::Git)),
            "busy" => stands(&mut world, 'a', Standing::Busy),
            _ => {
                // The round takes one transcript, and that is the one of another session.
                let other = "claude-code:a";
                world.write(other, &(header(other, None) + &moment(150)));
                world.add(89, Body::Session(session(160, other, Phase::Stop)));
                world.room = Some(1);
            }
        }
        let ended = world.round(Carried::default());
        assert!(world.has_event(11) && world.has_event(20), "{what}");
        assert!(world.links().is_empty(), "{what}");
        assert_eq!(ended.more, what == "postponed", "{what}");
        assert_eq!(world.log.is_empty(), what != "failed", "{what}");
        stands(&mut world, 'a', Standing::Unreached);
        world.drain();
        assert_eq!(links(&world, 'A'), ["one rewritten a"], "{what}");
        assert!(world.queue.is_empty(), "{what}");
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: the same when the rewrite comes in the middle of the drain, for a round that does not look
// at the event of the commit any more.
#[test]
fn a_rewrite_that_comes_later_waits_for_what_an_earlier_round_left() {
    for standing in [Standing::Failed(Fault::Git), Standing::Busy] {
        let mut world = replaced_before_decided("a");
        world.made(&id('A'), 102, &[]);
        world.made(&id('B'), 103, &[]);
        tell_the_rest(&mut world);
        stands(&mut world, 'a', standing);
        let first = world.round(Carried::default());
        world.add(20, rewrite(102, AMEND, &[('a', 'A')]));
        world.add(21, rewrite(103, AMEND, &[('A', 'B')]));
        world.round(first.carried);
        assert!(world.has_event(11) && world.has_event(20) && world.has_event(21));
        stands(&mut world, 'a', Standing::Unreached);
        world.drain();
        assert_eq!(links(&world, 'A'), ["one rewritten a"], "{standing:?}");
        assert_eq!(links(&world, 'B'), ["one rewritten A"], "{standing:?}");
        assert!(world.queue.is_empty());
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): the same when the drain gave its lock back in between, for a commit
// and for a rewrite that failed. Each is tried once, though nothing is wrong any more.
#[test]
fn a_rewrite_waits_in_the_next_turn_for_what_failed_in_an_earlier_one() {
    let next = |world: &World, carried: &Carried| {
        carried.for_next_turn(|event| world.queue.contains_key(&event.to_string()))
    };
    let mut world = replaced_before_decided("a");
    world.made(&id('A'), 102, &[]);
    tell_the_rest(&mut world);
    stands(&mut world, 'a', Standing::Failed(Fault::Git));
    let first = world.round(Carried::default());
    stands(&mut world, 'a', Standing::Unreached);
    world.add(20, rewrite(102, AMEND, &[('a', 'A')]));
    world.round(next(&world, &first.carried));
    assert!(world.has_event(11) && world.has_event(20));
    assert_eq!(world.tries(&name(11)), 1);
    world.drain();
    assert_eq!(links(&world, 'A'), ["one rewritten a"]);
    assert!(world.queue.is_empty());

    let mut world = self::world(&["a one agent"], "BC");
    world.add(1, rewrite(150, AMEND, &[('a', 'B')]));
    stands(&mut world, 'B', Standing::Failed(Fault::Git));
    let first = world.round(Carried::default());
    stands(&mut world, 'B', Standing::Here);
    world.add(2, rewrite(151, AMEND, &[('B', 'C')]));
    world.round(next(&world, &first.carried));
    assert!(world.has_event(1) && world.has_event(2));
    assert_eq!(world.tries(&name(1)), 1);
    world.drain();
    assert_eq!(links(&world, 'C'), ["one rewritten B"]);
    assert!(world.queue.is_empty());
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4, DECISIONS D56): an agent commits and amends twice. That the last commit has a
// link of its own is no reason to leave out where its content comes from.
#[test]
fn a_link_of_its_own_stands_beside_the_copied_one() {
    let mut world = World::new(200);
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    world.add(1, Body::Session(session(160, ONE, Phase::End)));
    for (n, made) in [(2, 'a'), (3, 'B'), (4, 'C')] {
        world.made(&id(made), 100 + n, &[]);
        world.add(n, Body::Commit(commit(100 + n, &id(made), &[ONE])));
    }
    stands(&mut world, 'a', Standing::Unreached);
    stands(&mut world, 'B', Standing::Unreached);
    world.add(5, rewrite(103, AMEND, &[('a', 'B')]));
    world.add(6, rewrite(104, AMEND, &[('B', 'C')]));
    world.drain();
    assert_eq!(links(&world, 'C'), ["one agent", "one rewritten B"]);
    assert!(world.queue.is_empty() && world.log.is_empty());
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: what leads to a rewrite that is set aside is done when its new commit is there, in the
// same round too.
#[test]
fn a_rewrite_that_is_done_is_not_set_aside() {
    let mut world = world(&["a one agent"], "BC");
    stands(&mut world, 'C', Standing::Failed(Fault::Git));
    world.add(2, rewrite(191, AMEND, &[('B', 'C')]));
    world.drain();
    world.drain();
    world.add(3, rewrite(190, AMEND, &[('a', 'B')]));
    world.drain();
    assert_eq!(world.set_aside, [name(2).to_string()]);
    assert_eq!(links(&world, 'B'), ["one rewritten a"]);
    assert!(world.queue.is_empty());
}

/// Drains until events are set aside, and gives their numbers. Then Git can be asked again, and what `repair` puts back
/// passes the links on, however late that is.
fn set_aside_and_back(mut world: World) -> Vec<u64> {
    for _ in 0..3 {
        assert!(world.set_aside.is_empty());
        world.drain();
    }
    let numbers = (1..100).filter(|n| world.failed.contains_key(&name(*n).to_string()));
    let numbers: Vec<u64> = numbers.collect();
    assert_eq!(world.set_aside.len(), numbers.len());
    for number in &numbers {
        assert_eq!(world.tried().count(&name(*number)), 0);
        assert!(!world.tried().is_decided(&name(*number)));
    }
    world.now += DAY;
    for made in world.commits.values_mut() {
        made.standing = Standing::Here;
    }
    let back = std::mem::take(&mut world.failed);
    world.queue.extend(back);
    world.drain();
    assert_eq!(links(&world, 'D'), ["one rewritten C"]);
    assert!(world.queue.is_empty());
    numbers
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.1, DECISIONS D56): a chain is set aside together, whichever of its
// events fails: what leads to it, and what follows from it. The others are done.
#[test]
fn a_chain_is_set_aside_together() {
    // `B` and `C` are gone. An event fails when Git cannot say whether its new commit is there.
    let chain = |fails: char| {
        let mut world = world(&["a one agent", "x two agent"], "DX");
        world.made(&id(fails), 100, &[]);
        stands(&mut world, fails, Standing::Failed(Fault::Git));
        world.add(1, rewrite(190, AMEND, &[('a', 'B')]));
        world.add(2, rewrite(191, AMEND, &[('B', 'C')]));
        world.add(3, rewrite(192, REBASE, &[('C', 'D')]));
        world.add(4, rewrite(193, REBASE, &[('x', 'X')]));
        world
    };
    for fails in ['B', 'C', 'D'] {
        assert_eq!(set_aside_and_back(chain(fails)), [1, 2, 3], "{fails}");
    }
    // What leads to the one that fails is needed by another one too, whose worktree is busy.
    let mut fork = chain('D');
    fork.made(&id('E'), 100, &[]);
    stands(&mut fork, 'E', Standing::Busy);
    fork.add(5, rewrite(194, REBASE, &[('B', 'E')]));
    assert_eq!(set_aside_and_back(fork), [1, 2, 3, 5]);
}

// REQ-CAPTURE-009: a round takes rewrites until it has 10,000 pairs, and the next one goes on from there: also from a
// commit that is gone, of which only the events of the round before know anything.
#[test]
fn the_rest_of_many_pairs_goes_to_the_next_round() {
    let mut world = World::new(200);
    let of = |digit: char, n: usize| commit_id(digit, n);
    let event = |pairs: Vec<(CommitId, CommitId)>| {
        Body::Rewrite(Rewrite {
            at: time(100),
            worktree: path(HERE),
            how: REBASE,
            pairs: Pairs::new(pairs).unwrap(),
        })
    };
    let events = MAX_PAIRS.div_ceil(250);
    for n in 0..events {
        let pairs = (0..250).map(|m| (of('a', 250 * n + m), of('b', 250 * n + m)));
        world.add(1 + n as u64, event(pairs.collect()));
    }
    let last = 1 + events as u64;
    world.add(last, event(vec![(of('b', 7), of('d', 7))]));
    world.made(&of('d', 7), 100, &[]);
    // Each event gives a link to a commit that is gone.
    for n in 0..events {
        let old = of('a', 250 * n + 7);
        world
            .ledger
            .insert(link_of(old, ONE, LinkKind::Agent, None));
    }
    let rounds = world.drain();
    assert_eq!(rounds.len(), 2);
    assert!(rounds[0].more);
    assert_eq!((rounds[0].kept.len(), rounds[0].settled.len()), (events, 0));
    // The second one has only the event that was left, and with it all are done.
    assert_eq!(rounds[1].settled.len(), events + 1);
    let pair = world.ledger.pair(&of('d', 7), &key(ONE));
    assert_eq!(pair.links()[0].origin(), Some(&of('b', 7)));
    assert!(world.queue.is_empty());
}

// REQ-CAPTURE-008: when the last round cannot write, the event of an earlier round that led to it stays with it.
#[test]
fn a_failure_in_a_later_round_keeps_what_led_to_it() {
    let mut world = world(&["a one agent"], "C");
    world.now = 200 + DAY;
    world.add(1, rewrite(100, AMEND, &[('a', 'B')]));
    world.add(2, rewrite(101, AMEND, &[('B', 'C')]));
    // The first round has the first event only.
    let second = world.queue.remove(&name(2).to_string()).unwrap();
    let mut first = world.clone();
    first.now = 110;
    let ended = first.round(Default::default());
    assert_eq!(ended.kept, [name(1)]);
    first.now = world.now;
    first.queue.insert(name(2).to_string(), second);
    first.store_fails = true;
    let ended = first.round(ended.carried);
    assert_eq!(ended.settled, []);
    assert!(first.has_event(1) && first.has_event(2));
    first.store_fails = false;
    first.drain();
    assert_eq!(links(&first, 'C'), ["one rewritten B"]);
    assert!(first.queue.is_empty());
}

/// The rebase left T alone, then T was amended. Its object is gone. Without the first
/// event this looks like a squash that only used T on the way from a to N.
fn a_rebase_that_left_one_alone(witness: u64) -> World {
    let mut w = world(&["a one agent", "b two agent"], "abN");
    w.add(witness, rewrite(160, REBASE, &[('T', 'T')]));
    w.add(3, rewrite(118, REBASE, &[('a', 'T')]));
    w.add(4, rewrite(129, AMEND, &[('T', 'N')]));
    w.add(5, rewrite(121, REBASE, &[('b', 'N')]));
    w
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (§5.4): the file naming T as real must survive
// a turn, a failed plan or a restart, even when its name sorts before the amendment.
// model: RealSource.AmendHasWitness, RealSource.OnlyAmendOrigin
#[test]
fn a_rebase_that_left_a_commit_unchanged_stays_with_its_amendment() {
    for witness in [1, 6] {
        for why in ["busy", "failed", "write"] {
            let mut w = a_rebase_that_left_one_alone(witness);
            w.add(7, rewrite(108, REBASE, &[('a', 'a')]));
            let mut direct = w.clone();
            direct.drain();
            let expected = ["one rewritten T", "two rewritten b"];
            assert_eq!(links(&direct, 'N'), expected);
            match why {
                "busy" => stands(&mut w, 'N', Standing::Busy),
                "failed" => stands(&mut w, 'N', Standing::Failed(Fault::Git)),
                _ => w.store_fails = true,
            }
            w.drain();
            assert!(w.has_event(4), "{why}");
            assert!(w.has_event(witness), "{why}");
            assert!(!w.has_event(7), "unrelated rebase, {why}");
            assert_eq!(w.tries(&name(witness)), 0, "{why}");
            stands(&mut w, 'N', Standing::Here);
            w.store_fails = false;
            w.drain();
            assert_eq!(links(&w, 'N'), expected, "{why}");
            assert!(w.queue.is_empty() && w.failed.is_empty(), "{why}");
        }
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (D109). A rebase reported after the amend
// failed still has to wait for it. Another amend of the same input can finish.
// model: RealSource.AmendHasWitness, Drain.OnlyFailuresCount
#[test]
fn a_late_rebase_waits_for_an_amend_that_already_failed() {
    let mut w = world(&["T one agent"], "UN");
    w.add(1, rewrite(110, AMEND, &[('T', 'U')]));
    stands(&mut w, 'U', Standing::Failed(Fault::Git));
    let first = w.round(Carried::default());
    assert_eq!(w.tries(&name(1)), 1);

    stands(&mut w, 'U', Standing::Here);
    w.add(2, rewrite(100, REBASE, &[('T', 'T')]));
    w.add(3, rewrite(120, AMEND, &[('T', 'N')]));
    let next = w.round(first.carried);
    assert!(w.has_event(1) && w.has_event(2) && !w.has_event(3));
    assert!(next.carried.is_waiting(&name(2)));
    assert_eq!((w.tries(&name(1)), w.tries(&name(2))), (1, 0));
    assert!(links(&w, 'U').is_empty());
    assert_eq!(links(&w, 'N'), ["one rewritten T"]);

    w.drain();
    assert_eq!(links(&w, 'U'), ["one rewritten T"]);
    assert!(w.queue.is_empty() && w.failed.is_empty());
}

// REQ-LINEAGE-001 (D109). An amend passed its links through a missing commit.
// As soon as the next amend takes them, the rebase that named the input can
// leave with both amends, even if it arrived a round after the first.
// model: RealSource.EveryAmendDecided
#[test]
fn the_rebase_leaves_with_an_amend_that_passed_its_links_on() {
    for late in [false, true] {
        let mut w = world(&["T one agent"], "N");
        w.add(1, rewrite(190, AMEND, &[('T', 'U')]));
        let mut carried = Carried::default();
        if late {
            carried = w.round(carried).carried;
            assert!(w.has_event(1));
        }
        w.add(2, rewrite(180, REBASE, &[('T', 'T')]));
        w.add(3, rewrite(191, AMEND, &[('U', 'N')]));
        let last = w.round(carried);
        assert_eq!(links(&w, 'N'), ["one rewritten U"]);
        assert_eq!(last.settled.len(), 3, "late={late}");
        assert!(w.queue.is_empty() && w.failed.is_empty());
    }
}

// REQ-CAPTURE-008, REQ-LINEAGE-001 (§5.1 and §5.4). The evidence must be there
// when a completed repair returns the failed chain. The witness itself never failed.
// model: RealSource.EveryAmendDecided
#[test]
fn an_unchanged_pair_goes_aside_with_the_amendment_that_needs_it() {
    let mut w = a_rebase_that_left_one_alone(1);
    w.store_fails = true;
    for _ in 0..3 {
        w.drain();
    }
    assert!(w.failed.contains_key(&name(4).to_string()));
    assert!(w.failed.contains_key(&name(1).to_string()));
    assert_eq!(w.tries(&name(1)), 0);
    w.queue.extend(std::mem::take(&mut w.failed));
    w.store_fails = false;
    w.drain();
    assert_eq!(links(&w, 'N'), ["one rewritten T", "two rewritten b"]);
    assert!(w.queue.is_empty());
}

// REQ-CAPTURE-009, REQ-LINEAGE-001. Even a whole batch of evidence leaves
// room for its amend in the second round. The shell can still remember the
// amend in its summary of earlier overflow after handing its file over.
// model: RealSource.AmendHasWitness, RealSource.EveryAmendDecided
#[test]
fn a_full_batch_of_rebase_inputs_leaves_room_for_the_amend() {
    let mut w = world(&["a one agent", "b two agent"], "abN");
    let events = MAX_PAIRS.div_ceil(250) as u64;
    for n in 1..=events {
        w.add(n, rewrite(100, REBASE, &[('T', 'T'); 250]));
    }
    let amend = rewrite(129, AMEND, &[('T', 'N')]);
    let later = [file(name(100), bytes(amend.clone()))];
    w.replaced = batch(later, &Carried::default()).replaced;
    w.add(100, amend);
    w.add(101, rewrite(118, REBASE, &[('a', 'T')]));
    w.add(102, rewrite(121, REBASE, &[('b', 'N')]));
    let first = w.round(Carried::default());
    assert!(first.more && first.settled.is_empty());
    assert_eq!(first.kept.len(), events as usize);
    let next = first
        .carried
        .for_next_turn(|event| w.queue.contains_key(&event.to_string()));
    let last = w.round(next);
    assert!(!last.more && !last.is_stalled);
    assert_eq!(links(&w, 'N'), ["one rewritten T", "two rewritten b"]);
    assert!(w.queue.is_empty());
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINEAGE-001. One file contains T → T and
// x → X. After two failed writes of x's link the amend of T arrives behind a
// full batch. Moving just the first file on a third failure would leave the
// next turn to infer that T was temporary and give a's origin to N.
// model: SourceBatches.OnlyJointAttempts, SourceBatches.KeepTheCount, SourceBatches.OnlyRealOrigin
#[test]
fn the_last_try_waits_for_an_amend_beyond_the_pair_limit() {
    let mut w = world(&["a one agent", "b two agent", "x one agent"], "abNXY");
    w.add(1, rewrite(100, REBASE, &[('T', 'T'), ('x', 'X')]));
    w.store_fails = true;
    w.drain();
    w.drain();
    assert_eq!(w.tries(&name(1)), 2);

    // A separate file leads on from X and needs the link that has yet to arrive.
    w.add(2, rewrite(105, AMEND, &[('X', 'Y')]));
    for n in 0..MAX_PAIRS.div_ceil(250) as u64 {
        w.add(3 + n, rewrite(110, REBASE, &[('c', 'c'); 250]));
    }
    w.add(100, rewrite(129, AMEND, &[('T', 'N')]));
    w.add(101, rewrite(118, REBASE, &[('a', 'T')]));
    w.add(102, rewrite(121, REBASE, &[('b', 'N')]));
    let first = w.round(Carried::default());
    assert!(first.more && !first.is_stalled && first.set_aside.is_empty());
    assert_eq!(w.tries(&name(1)), 2);
    assert_eq!(w.queue.len(), 5);
    assert!(w.has_event(1) && w.has_event(2) && w.has_event(100));
    assert_eq!(w.tries(&name(2)), 0);

    let next = first
        .carried
        .for_next_turn(|event| w.queue.contains_key(&event.to_string()));
    let mut still_failing = w.clone();
    let last = still_failing.round(next.clone());
    assert!(!last.more && !last.is_stalled);
    for event in [1, 2, 100] {
        assert!(still_failing.failed.contains_key(&name(event).to_string()));
        assert!(!still_failing.has_event(event));
    }

    w.store_fails = false;
    let last = w.round(next);
    assert!(!last.more && !last.is_stalled);
    assert_eq!(links(&w, 'N'), ["one rewritten T", "two rewritten b"]);
    assert_eq!(links(&w, 'X'), ["one rewritten x"]);
    assert_eq!(links(&w, 'Y'), ["one rewritten X"]);
    assert!(w.queue.is_empty() && w.failed.is_empty());
}

// REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-CAPTURE-009. Reverse the file
// order. The amendment has failed twice. Its recent timestamp must not
// keep it asleep when the rebase finally fits beside it.
// model: SourceBatches.OnlyJointAttempts, SourceBatches.KeepTheCount, SourceBatches.EveryBatchDrains
#[test]
fn the_last_try_of_a_recent_amend_waits_for_the_rebase_too() {
    let mut w = world(&["T one agent", "x two agent"], "NX");
    w.add(1, rewrite(180, AMEND, &[('T', 'N')]));
    w.store_fails = true;
    w.drain();
    w.drain();
    assert_eq!(w.tries(&name(1)), 2);
    for n in 0..MAX_PAIRS.div_ceil(250) as u64 {
        w.add(2 + n, rewrite(110, REBASE, &[('c', 'c'); 250]));
    }
    w.add(100, rewrite(170, REBASE, &[('T', 'T'), ('x', 'X')]));
    let first = w.round(Carried::default());
    assert!(first.more && !first.is_stalled && first.set_aside.is_empty());
    assert_eq!(w.tries(&name(1)), 2);
    assert_eq!(w.queue.len(), 2);

    // The lock can also be retained for both rounds. A repeated failure
    // on the second one puts the complete chain aside.
    let mut failing = w.clone();
    let last = failing.round(first.carried.clone());
    assert!(!last.more && !last.is_stalled);
    for event in [1, 100] {
        assert!(failing.failed.contains_key(&name(event).to_string()));
        assert!(!failing.has_event(event));
    }
    w.store_fails = false;
    let last = w.round(first.carried);
    assert!(!last.more && !last.is_stalled);
    assert_eq!(links(&w, 'N'), ["one rewritten T"]);
    assert_eq!(links(&w, 'X'), ["two rewritten x"]);
    assert!(w.queue.is_empty() && w.failed.is_empty());
}
