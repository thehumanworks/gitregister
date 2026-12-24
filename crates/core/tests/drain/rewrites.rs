//! What amend and rebase do to the links (ARCHITECTURE section 5.4): the copies as such, and whole drains of the events.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Opening, States, begin};
use register_core::drain::{
    Carried, Copied, Fault, MAX_PAIRS, Parsed, Replaced, Sessions, Standing, Tried, copy_links,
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
    copy_links(replaced, ledger, passed, &here).unwrap()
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
    let copied = copy_links(chain, &ledger, &Sessions::new(), &here).unwrap();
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
    let copied = copy_links(rebase, &ledger, &Sessions::new(), &here).unwrap();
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
                copy_links(replaced, &ledger, &Sessions::new(), here).unwrap()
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
        replaced: BTreeSet::new(),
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
            world.replaced.insert(id('a'));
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

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): a rebase that was aborted names no commit, and a pair of a commit with itself
// says nothing of it. One that Git does not have cannot be decided, whoever names it.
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
