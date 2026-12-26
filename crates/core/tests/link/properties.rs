//! Laws of the decision over generated sessions, some of which are garbage.

use std::cell::Cell;
use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::link::{
    Call, Commit, Edit, NoLink, NoToolCommit, Observer, Session, commits, decide,
};
use register_core::record::{Body, Link, Parsed, Record, parse};
use register_kernel::limits::MAX_TIME;

use crate::case::{Case, Decided, ID, SHOWN, call, tags, time, words};
use crate::support::{Rng, check};

const KEYS: [&str; 9] = [
    "a:1", "a:2", "a:3", "a:4", "a:5", "b:1", "b:2", "b:3", "c:1",
];
const HERE: [&str; 3] = ["/w", "/w/", "/w/sub"];
const AWAY: [&str; 6] = ["/w2", "/w/in", "/w/in/src", "", "w", "/w/.."];
const FILES_HERE: [&str; 4] = ["/w/x", "/w/y", "/w/./z", "/w/unchanged"];
const FILES_AWAY: [&str; 6] = ["/w2/x", "/w/in/x", "x", "", "/", "/w/../w/x"];
const COMMANDS: [&str; 5] = ["git commit", "make", "", "git log", "a;git pull"];
const OUTPUTS: [&str; 4] = [SHOWN, "ok", "", "[main 1234567] y"];

#[derive(Debug, Clone)]
struct World {
    commit: Commit<'static>,
    sessions: BTreeMap<SessionKey, Session<'static>>,
    observer: Observer,
}

impl World {
    fn decide(&self) -> Decided {
        decide(&self.commit, &self.sessions, &self.observer, time(200)).unwrap()
    }
}

fn any_time(rng: &mut Rng) -> Option<Time> {
    match rng.below(12) {
        0 => None,
        1 => Some(time(0)),
        2 => Some(time(MAX_TIME)),
        _ => Some(time(5 + rng.below(8) as u64)),
    }
}

/// A session with `size` edits and calls, most of them in the worktree when `is_here`, else none.
fn session(rng: &mut Rng, size: usize, is_here: bool) -> Session<'static> {
    let mut place = |here: &[&'static str], away: &[&'static str]| {
        let is_here = is_here && rng.below(5) > 0;
        *rng.pick(if is_here { here } else { away })
    };
    let paths: Vec<_> = (0..size).map(|_| place(&FILES_HERE, &FILES_AWAY)).collect();
    let directories: Vec<_> = (0..size).map(|_| place(&HERE, &AWAY)).collect();
    let edits = paths.into_iter().map(|path| Edit {
        at: any_time(rng),
        path,
    });
    let mut session = Session {
        edits: edits.collect(),
        ..Session::default()
    };
    for directory in directories {
        session.calls.push(Call {
            start: any_time(rng),
            end: any_time(rng),
            cwd: (rng.below(9) > 0).then_some(directory),
            commits: rng.below(9) > 0 && commits(rng.pick(&COMMANDS)),
            output: (rng.below(3) == 0).then(|| words(rng.pick(&OUTPUTS))),
        });
    }
    session.last = any_time(rng);
    if rng.below(2) == 0 {
        session.parent = SessionKey::new(rng.pick(&KEYS));
    }
    session
}

fn world(rng: &mut Rng, size: usize) -> World {
    let mut sessions = BTreeMap::new();
    for _ in 0..size {
        let key = SessionKey::new(rng.pick(&KEYS)).unwrap();
        let count = rng.below(4);
        sessions.insert(key, session(rng, count, true));
    }
    let mut changed = BTreeMap::new();
    for path in ["x", "y", "z", "in/x", "gone"] {
        if rng.below(4) > 0 {
            changed.insert(path.as_bytes(), any_time(rng));
        }
    }
    let mut markers = BTreeMap::new();
    for provider in ["a", "b", "nobody"] {
        if rng.below(3) > 0 {
            // `4` and `5` are only of the provider `a`, `9` is of none, and the last one is not an ID.
            let native = *rng.pick(&["1", "2", "4", "5", "9", "a:1"]);
            let native = (rng.below(2) == 0).then(|| native.to_string());
            markers.insert(provider.to_string(), native);
        }
    }
    World {
        commit: Commit {
            id: CommitId::new(ID).unwrap(),
            time: any_time(rng).unwrap_or(time(8)),
            worktree: if rng.below(20) == 0 { "" } else { "/w" },
            others: vec!["/w2", "/w/in", "/w"],
            changed,
        },
        sessions,
        observer: match rng.below(4) {
            0 => Observer::Scan,
            _ => Observer::Hook { markers },
        },
    }
}

/// The evidence of a decided session that starts with `start`.
fn evidence(decided: &Result<Link, NoLink>, start: &str) -> Option<String> {
    tags(decided).into_iter().find(|tag| tag.starts_with(start))
}

/// Whether the session shows itself in the worktree both at or before the commit and at or after it.
fn is_at_work(world: &World, session: &Session<'_>) -> bool {
    let mut moments: Vec<Time> = Vec::new();
    for edit in &session.edits {
        moments.extend(edit.at.filter(|_| FILES_HERE.contains(&edit.path)));
    }
    for call in &session.calls {
        let is_here = call.cwd.is_some_and(|cwd| HERE.contains(&cwd));
        moments.extend(call.start.filter(|_| is_here));
        moments.extend(call.end.filter(|_| is_here));
        let is_open = call.start.is_some() && call.end.is_none();
        moments.extend(session.last.filter(|_| is_here && is_open));
    }
    let at = world.commit.time;
    world.commit.worktree == "/w"
        && moments.iter().any(|moment| *moment <= at)
        && moments.iter().any(|moment| *moment >= at)
}

// REQ-LINK-006, REQ-LINK-007, REQ-LINK-008: (a) every link is one that a record accepts and reads back, (e) a scan has no
// marker and says that it is a scan, (f) every link has one of the three kinds of evidence. And the evidence that says who
// committed is that of one session.
#[test]
fn every_link_is_a_valid_record_with_evidence() {
    check(6000, 9, world, |world| {
        let decided = world.decide();
        let is_scan = world.observer == Observer::Scan;
        assert!(decided.keys().eq(world.sessions.keys()));
        for (key, link) in &decided {
            let Ok(link) = link else { continue };
            assert_eq!((link.session(), link.commit()), (key, &world.commit.id));
            let has = |start| evidence(&decided[key], start).is_some();
            assert!(has("env:") || has("tool-commit") || has("files:"));
            assert_eq!(has("scan"), is_scan);
            assert!(!(is_scan && has("env:")));
            let record = Record::new(Body::Link(link.clone())).unwrap();
            assert_eq!(parse(record.encode()), Ok(Parsed::Known(record)));
        }
        let with = |tag| {
            let decided = decided.values();
            decided.filter(|one| evidence(one, tag).is_some()).count()
        };
        assert!(with("tool-commit") <= 1);
        assert!(["env:a", "env:b"].into_iter().all(|tag| with(tag) <= 1));
        true
    });
}

// REQ-LINK-008: a marker that names one of the sessions is that session's and nobody else's, and takes nothing but the
// marker from the others. One that names no session of its provider says what one without a name says.
#[test]
fn a_marker_with_a_name_is_of_the_session_that_it_names() {
    check(6000, 9, world, |world| {
        let Observer::Hook { markers } = &world.observer else {
            return true;
        };
        let decided = world.decide();
        let mut nameless = world.clone();
        nameless.observer = Observer::Hook {
            markers: markers.keys().map(|one| (one.clone(), None)).collect(),
        };
        let nameless = nameless.decide();
        for (key, link) in &decided {
            let marker = markers.get(key.provider());
            let native = marker.and_then(Option::as_deref);
            let mut sessions = world.sessions.keys();
            let is_given = sessions
                .any(|one| one.provider() == key.provider() && Some(one.native()) == native);
            if is_given {
                let has_marker = evidence(link, "env:").is_some();
                assert_eq!(has_marker, Some(key.native()) == native);
                for tag in ["tool-commit", "files:"] {
                    assert_eq!(evidence(link, tag), evidence(&nameless[key], tag));
                }
            } else {
                assert_eq!(link, &nameless[key]);
            }
        }
        true
    });
}

// REQ-LINK-008: (b) A session without a link can be left out, and the others keep their answers, except that
// - when it had a call that qualifies (`SeveralSessions`), another session that qualifies can gain `tool-commit`, and the
//   marker can move with it;
// - when it was at work in the worktree, or started another of the sessions, the families of its provider are others
//   without it, and only the marker of that provider can move.
// `files` never changes.
#[test]
fn a_session_without_a_link_matters_only_where_sessions_are_told_apart() {
    check(6000, 9, world, |world| {
        let before = world.decide();
        for (key, link) in &before {
            let Err(why) = link else { continue };
            let mut without = world.clone();
            let removed = without.sessions.remove(key).unwrap();
            let qualified = why.tool_commit == NoToolCommit::SeveralSessions;
            let mut others = without.sessions.values();
            let is_parent = others.any(|other| other.parent.as_ref() == Some(key));
            let has_family = is_parent || is_at_work(world, &removed);
            for (other, after) in &without.decide() {
                let before = &before[other];
                if !qualified && !(has_family && other.provider() == key.provider()) {
                    assert_eq!(before, after);
                }
                assert_eq!(evidence(before, "files:"), evidence(after, "files:"));
                let tool = [before, after].map(|one| evidence(one, "tool-commit").is_some());
                assert!(tool[0] == tool[1] || (qualified && tool[1]));
            }
        }
        true
    });
}

// REQ-LINK-007: (c) Sessions that never were in the worktree, that started none of the others and that no marker names
// change nothing.
#[test]
fn sessions_elsewhere_change_nothing() {
    let with_others = |rng: &mut Rng, size| {
        let world = world(rng, size);
        let others: Vec<_> = (0..1 + rng.below(4))
            .map(|number| {
                let provider = *rng.pick(&["a", "b", "c"]);
                let key = SessionKey::new(&format!("{provider}:away{number}")).unwrap();
                (key, session(rng, 3, false))
            })
            .collect();
        (world, others)
    };
    check(6000, 9, with_others, |(world, others)| {
        let before = world.decide();
        let mut more = world.clone();
        more.sessions.extend(others.iter().cloned());
        let mut after = more.decide();
        for (key, _) in others {
            assert!(after.remove(key).unwrap().is_err());
        }
        before == after
    });
}

// REQ-LINK-007: a line for another commit in the output of a call never adds `tool-commit` for this one, and never takes it
// away when the output names this one. (Outputs with more words than are kept are in `words.rs`.)
#[test]
fn a_line_for_another_commit_adds_no_evidence() {
    const PARTS: [&str; 7] = [
        SHOWN,
        "[main (root-commit) 3f786850e387] x",
        "[main 1234567] y",
        "3f78685",
        "[main 3f78684",
        "ok",
        "",
    ];
    const LINES: [&str; 4] = [
        "[main 1234567] y",
        "[detached HEAD 3f78684] y",
        "[a/b (root-commit) 3f786850e388] [main 1234567]",
        "[main ABCDEF0123]",
    ];
    let case = |rng: &mut Rng, size| {
        let count = rng.below(size + 1);
        let mut lines: Vec<&str> = (0..count).map(|_| *rng.pick(&PARTS)).collect();
        let before = lines.join("\n");
        let place = rng.below(count + 1);
        lines.insert(place, *rng.pick(&LINES));
        (before, lines.join("\n"), *rng.pick(&COMMANDS))
    };
    let lost = Cell::new(0);
    check(3000, 6, case, |(before, after, command)| {
        let has = |output: &str| {
            let call = Call {
                output: Some(words(output)),
                ..call(90, 110, command)
            };
            let case = Case::new().session("a:1", &[], &[call]);
            case.of("a:1") == "agent tool-commit"
        };
        let (was, is) = (has(before), has(after));
        lost.set(lost.get() + u32::from(was && !is));
        let names_this = before.contains("3f78685") || before.contains("3f786850e387");
        is == names_this && (was || !is)
    });
    // The rule was at work.
    assert!(lost.get() > 100, "{}", lost.get());
}

// REQ-LINK-008: (d) the order of the edits and of the calls says nothing. The sessions come as a map, which has one order.
#[test]
fn the_order_of_edits_and_calls_does_not_matter() {
    check(3000, 9, world, |world| {
        let mut turned = world.clone();
        for session in turned.sessions.values_mut() {
            session.edits.reverse();
            session.calls.reverse();
        }
        turned.decide() == world.decide()
    });
}
