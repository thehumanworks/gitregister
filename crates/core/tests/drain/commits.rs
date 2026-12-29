//! The rules for one commit: candidates, when it is decided, and what is recorded.

use std::collections::{BTreeMap, BTreeSet};

use register_core::detect::Custom;
use register_core::drain::{
    Before, Candidates, History, Member, Presence, SessionFacts, SessionState, candidates, decide,
    is_due, is_over, paths, to_add,
};
use register_core::event::{self, AbsolutePath, Phase};
use register_core::ids::{SessionKey, SnapshotId};
use register_core::json;
use register_core::ledger::Ledger;
use register_core::link::Observer;
use register_core::record::{Body, Evidence, Link, LinkKind, Record, Void};
use register_core::redaction::{Options, redact_transcript};

use crate::events::{DAY, HERE, ONE, TWO, commit, commit_id, key, path, session, time};
use crate::format::{call, edit, given, header, moment, read_facts};
use crate::world::say;

const MONTH: u64 = 30 * DAY;

fn states(events: &[event::Session]) -> BTreeMap<SessionKey, SessionState> {
    let mut states: BTreeMap<SessionKey, SessionState> = BTreeMap::new();
    for event in events {
        let state = states.remove(&event.session);
        let state = SessionState::fold(state, [event]).unwrap();
        states.insert(event.session.clone(), state);
    }
    states
}

fn at_work_in(cwd: &str) -> event::Session {
    event::Session {
        cwd: path(cwd),
        ..session(100, ONE, Phase::Stop)
    }
}

fn of(commit: &event::Commit, events: &[event::Session], worktrees: &[&str]) -> Candidates {
    let worktrees: Vec<AbsolutePath> = worktrees.iter().map(|one| path(one)).collect();
    candidates(commit, &states(events), &worktrees)
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Place"): a directory inside this worktree, of which the innermost decides.
#[test]
fn a_candidate_has_a_directory_in_this_worktree() {
    let inner = "/work/project/trees/side";
    let cases: &[(&str, &[&str], bool)] = &[
        (HERE, &[HERE], true),
        ("/work/project/src/deep", &[HERE], true),
        ("/work/project2", &[HERE, "/work/project2"], false),
        ("/work", &[HERE], false),
        (inner, &[HERE], true),
        (inner, &[HERE, inner], false),
        ("/work/project/trees", &[HERE, inner], true),
        // The worktree of the commit is inside another one.
        ("/work/project/src", &["/work", HERE], true),
        ("/work/project/../project", &[HERE], false),
    ];
    for (cwd, worktrees, is_here) in cases {
        let commit = commit(100, &commit_id('a', 1), &[]);
        let found = of(&commit, &[at_work_in(cwd)], worktrees);
        assert_eq!(found.sessions.len(), usize::from(*is_here), "{cwd}");
        assert!(found.search.is_empty());
    }
    // One of several directories is enough.
    let commit = commit(100, &commit_id('a', 1), &[]);
    let events = [at_work_in("/other"), at_work_in(HERE)];
    assert_eq!(of(&commit, &events, &[HERE]).sessions, [key(ONE)]);
}

// REQ-LINK-008 (FORMATS section 6): a session whose directories were cut short counts as present everywhere.
#[test]
fn a_session_with_too_many_directories_is_a_candidate() {
    let elsewhere = |count| -> Vec<event::Session> {
        let one = |n| at_work_in(&format!("/other/{n}"));
        (0..count).map(one).collect()
    };
    let commit = commit(100, &commit_id('a', 1), &[]);
    for (count, is_candidate) in [(64, 0), (65, 1)] {
        let found = of(&commit, &elsewhere(count), &[HERE]);
        assert_eq!(found.sessions.len(), is_candidate, "{count}");
    }
}

// REQ-NFR-004: the last event is not older than 30 days before the commit.
#[test]
fn a_candidate_was_heard_of_lately() {
    let at = 100 + MONTH;
    for (at, is_candidate) in [(0, true), (100, true), (at, true), (at + 1, false)] {
        let commit = commit(at, &commit_id('a', 1), &[]);
        let found = of(&commit, &[at_work_in(HERE)], &[HERE]);
        assert_eq!(found.sessions.len(), usize::from(is_candidate), "{at}");
        // The start of a session does not matter, and neither does its end.
        for (phase, last) in [(Phase::Stop, at), (Phase::End, at)] {
            let events = [session(1, ONE, Phase::Start), session(last, ONE, phase)];
            assert_eq!(of(&commit, &events, &[HERE]).sessions, [key(ONE)]);
        }
    }
}

// REQ-NFR-004: 64 candidates, the latest first; and the one that a marker names in any case.
#[test]
fn there_are_64_candidates_and_the_named_one() {
    let name = |n: u64| format!("claude-code:s{n:02}");
    let events: Vec<event::Session> = (0..70)
        .map(|n| session(100 + n / 2, &name(n), Phase::Stop))
        .collect();
    let expected: Vec<SessionKey> = (3..35)
        .rev()
        .flat_map(|half| [key(&name(2 * half)), key(&name(2 * half + 1))])
        .collect();
    let plain = commit(200, &commit_id('a', 1), &["claude-code"]);
    assert_eq!(of(&plain, &events, &[HERE]).sessions, expected);
    // One that is among them, and one that is not.
    let named = commit(200, &commit_id('a', 1), &[name(69).as_str()]);
    assert_eq!(of(&named, &events, &[HERE]).sessions, expected);
    let named = commit(200, &commit_id('a', 1), &[name(1).as_str()]);
    let found = of(&named, &events, &[HERE]);
    assert_eq!(found.sessions[..64], expected);
    assert_eq!(found.sessions[64..], [key(&name(1))]);
    assert!(found.search.is_empty());
}

// REQ-LINK-008 (DECISIONS D33): a marker is enough, wherever and whenever the session was; without a state it is
// looked for.
#[test]
fn a_named_session_is_a_candidate_or_looked_for() {
    let named = commit(
        100 + 2 * MONTH,
        &commit_id('a', 1),
        &[ONE, "codex:three", "other"],
    );
    let found = of(&named, &[at_work_in("/other")], &[HERE]);
    assert_eq!(found.sessions, [key(ONE)]);
    assert_eq!(found.search, [key("codex:three")]);
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again")
#[test]
fn a_commit_is_decided_once_and_again_when_there_is_news() {
    let (at, now) = (time(1000), time(1000 + DAY));
    let late = time(1001 + DAY);
    let waiting = Before {
        is_decided: true,
        has_news: false,
        is_awaited: true,
    };
    let undecided = Before {
        is_decided: false,
        ..waiting
    };
    let news = Before {
        has_news: true,
        ..waiting
    };
    // Nobody is left to wait for.
    let alone = Before {
        is_awaited: false,
        ..waiting
    };
    let cases = [
        (undecided, now, true),
        (waiting, now, false),
        // The day is over: once more, and for the last time.
        (waiting, late, true),
        (undecided, late, true),
        (news, now, true),
        (alone, now, true),
    ];
    for (before, now, expected) in cases {
        assert_eq!(is_due(at, now, before), expected, "{before:?} {now:?}");
    }
    // A clock that was wrong does not make an event wait for years.
    let cases = [
        (1000, false),
        (999, false),
        (1000 + DAY, false),
        (1001 + DAY, true),
    ];
    for (other, is_past) in cases {
        assert_eq!(is_over(at, time(other)), is_past, "{other}");
        assert_eq!(is_over(time(other), at), is_past, "{other}");
    }
}

pub fn facts(lines: &[String]) -> SessionFacts {
    facts_under(None, lines)
}

/// The same for a session that another one started.
pub fn facts_under(parent: Option<&str>, lines: &[String]) -> SessionFacts {
    let text = header(ONE, parent) + &lines.concat();
    let custom = Custom::new(&[], &[]).unwrap();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: json::Limits::TRANSCRIPT_LINE,
    };
    let redacted = redact_transcript(text.as_bytes(), &options).unwrap();
    let snapshot = SnapshotId::new(&"9a".repeat(32)).unwrap();
    SessionFacts::read(
        snapshot,
        "any",
        given(&key(ONE)),
        &redacted.transcript,
        read_facts,
    )
    .unwrap()
}

/// A decision about a commit at 100 that changed `src/a.rs`.
struct Case {
    markers: Vec<&'static str>,
    members: Vec<(&'static str, Option<SessionFacts>, Presence)>,
}

impl Case {
    fn new(markers: &[&'static str]) -> Case {
        Case {
            markers: markers.to_vec(),
            members: Vec::new(),
        }
    }

    fn with(mut self, session: &'static str, lines: &[String], presence: Presence) -> Case {
        self.members.push((session, Some(facts(lines)), presence));
        self
    }

    fn without_facts(mut self, session: &'static str, presence: Presence) -> Case {
        self.members.push((session, None, presence));
        self
    }

    /// The links in words, and whether the decision is early.
    fn decide(&self) -> (Vec<String>, bool) {
        self.decide_at(105 + DAY)
    }

    fn decide_at(&self, now: u64) -> (Vec<String>, bool) {
        let commit = commit(105, &commit_id('a', 1), &self.markers);
        let history = History {
            time: time(100),
            changed: [(b"src/a.rs".to_vec(), None)].into(),
        };
        let members = self.members.iter().map(|(session, facts, presence)| {
            let member = Member {
                facts: facts.as_ref(),
                presence: *presence,
            };
            (key(session), member)
        });
        let members = members.collect();
        let observer = Observer::from(&commit);
        let here = [path(HERE)];
        let decided = decide(&commit, &observer, &history, &here, &members, time(now)).unwrap();
        for link in &decided.links {
            assert_eq!((link.at(), link.commit()), (time(105), &commit_id('a', 1)));
        }
        (decided.links.iter().map(say).collect(), decided.is_early)
    }
}

/// Where Git says which commit it made.
pub fn shown() -> String {
    format!("[main {}] x", &commit_id('a', 1).as_str()[..7])
}

// REQ-LINK-008: a transcript of an open session that does not reach past the commit makes a decision early.
#[test]
fn a_decision_is_early_while_an_open_transcript_is_behind() {
    use Presence::{Closed, Open, Unread};
    let cases = [
        (Some(99), Open, true),
        // The call that made the commit can have begun in the same second.
        (Some(100), Open, true),
        (Some(101), Open, false),
        // A transcript without any time does not reach past anything.
        (None, Open, true),
        (Some(99), Closed, false),
        (Some(101), Unread, true),
    ];
    for (last, presence, is_early) in cases {
        let lines: Vec<String> = last.map(moment).into_iter().collect();
        let case = Case::new(&[]).with(ONE, &lines, presence);
        assert_eq!(
            case.decide(),
            (Vec::new(), is_early),
            "{last:?} {presence:?}"
        );
    }
    // One that cannot be read at any time is not waited for.
    for (presence, is_early) in [(Open, false), (Closed, false), (Unread, true)] {
        let case = Case::new(&[]).without_facts(ONE, presence);
        assert_eq!(case.decide().1, is_early, "{presence:?}");
    }
    assert_eq!(Case::new(&[]).decide(), (Vec::new(), false));
}

// REQ-LINK-007, REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): the words of a command say who committed only
// when no other open session can still show the commit ID.
#[test]
fn the_words_of_a_command_wait_for_the_transcripts_that_are_behind() {
    use Presence::{Closed, Open, Unread};
    let words = [
        edit(90, "src/a.rs"),
        call(95, Some((110, "ok")), "git commit"),
    ];
    let id = [
        edit(90, "src/a.rs"),
        call(95, Some((110, &shown())), "make"),
    ];
    let (behind, past) = ([moment(99)], [moment(101)]);
    let one = |lines: &[String]| Case::new(&[]).with(ONE, lines, Open);
    let files = "claude-code:one assisted files:1";
    let made = "claude-code:one agent files:1 tool-commit";
    let cases = [
        ("alone", one(&words), made, false),
        (
            "the other is past",
            one(&words).with(TWO, &past, Open),
            made,
            false,
        ),
        (
            "the other is behind",
            one(&words).with(TWO, &behind, Open),
            files,
            true,
        ),
        (
            "the other has ended",
            one(&words).with(TWO, &behind, Closed),
            made,
            false,
        ),
        (
            "the other was not read",
            one(&words).without_facts(TWO, Unread),
            files,
            true,
        ),
        (
            "nothing is known",
            one(&words).without_facts(TWO, Open),
            made,
            false,
        ),
        (
            "the ID is in the output",
            one(&id).with(TWO, &behind, Open),
            made,
            true,
        ),
    ];
    for (note, case, link, is_early) in cases {
        assert_eq!(case.decide(), (vec![link.to_string()], is_early), "{note}");
    }
    // Its own transcript is waited for like any other: the call is still open, and its output may name other commits.
    let open = [
        edit(90, "src/a.rs"),
        call(95, None, "git commit"),
        moment(100),
    ];
    assert_eq!(one(&open).decide(), (vec![files.to_string()], true));
}

// REQ-LINK-007, REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): the words of a call count when the transcript of its
// own session reaches past the commit, when the session has ended and when the day is over. The commit ID counts at once.
#[test]
fn the_words_of_a_call_wait_for_the_rest_of_its_own_transcript() {
    use Presence::{Closed, Open};
    let files = "claude-code:one assisted files:1";
    let made = "claude-code:one agent files:1 tool-commit";
    let then = |end| vec![edit(90, "src/a.rs"), call(100, end, "git commit")];
    let with = |mut lines: Vec<String>, at| {
        lines.push(moment(at));
        lines
    };
    let other = "[main 1234567] x";
    let cases = [
        ("open", then(None), Open, files, true),
        ("open, and ended", then(None), Closed, made, false),
        // A call that ends in the second of the commit does not reach past it. The next entry does.
        ("no ID", then(Some((100, "ok"))), Open, files, true),
        ("an ID", then(Some((100, &shown()))), Open, made, true),
        (
            "an entry in that second",
            with(then(Some((100, "ok"))), 100),
            Open,
            files,
            true,
        ),
        (
            "an entry after it",
            with(then(Some((100, "ok"))), 101),
            Open,
            made,
            false,
        ),
        ("over", then(Some((101, "ok"))), Open, made, false),
        ("another ID", then(Some((101, other))), Open, files, false),
    ];
    for (note, lines, presence, link, is_early) in cases {
        let case = Case::new(&[]).with(ONE, &lines, presence);
        assert_eq!(case.decide(), (vec![link.to_string()], is_early), "{note}");
        let last = if note == "another ID" { files } else { made };
        assert_eq!(
            case.decide_at(106 + DAY),
            (vec![last.to_string()], false),
            "{note}"
        );
    }
}

// REQ-LINK-008: a marker without a name goes where `tool-commit` goes, so it waits as well. One with a name does not.
#[test]
fn a_marker_without_a_name_waits_with_the_words() {
    use Presence::Open;
    let words = [call(95, Some((110, "ok")), "git commit")];
    let edits = [edit(90, "src/a.rs"), words[0].clone()];
    let behind = [moment(99)];
    let cases: [(&[&str], &[String], &[&str]); 6] = [
        (&["claude-code"], &words, &[]),
        (
            &["claude-code"],
            &edits,
            &["claude-code:one assisted files:1"],
        ),
        (&[ONE], &words, &["claude-code:one agent env:claude-code"]),
        (
            &[ONE],
            &edits,
            &["claude-code:one agent env:claude-code files:1"],
        ),
        (&[TWO], &words, &["claude-code:two agent env:claude-code"]),
        // A name that nobody has is none.
        (&["claude-code:three"], &words, &[]),
    ];
    for (markers, lines, expected) in cases {
        let case = Case::new(markers)
            .with(ONE, lines, Open)
            .with(TWO, &behind, Open);
        let expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
        assert_eq!(case.decide(), (expected, true), "{markers:?}");
    }
    // The other one is done, and all of it is recorded.
    let case = Case::new(&["claude-code"]).with(ONE, &edits, Open);
    let case = case.with(TWO, &behind, Presence::Closed);
    let all = "claude-code:one agent env:claude-code files:1 tool-commit";
    assert_eq!(case.decide(), (vec![all.to_string()], false));
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): when the day is over nobody is waited for, so what was held
// back is recorded as the table gives it.
#[test]
fn the_last_decision_holds_nothing_back() {
    use Presence::{Open, Unread};
    let edits = [
        edit(90, "src/a.rs"),
        call(95, Some((110, "ok")), "git commit"),
    ];
    let behind = [moment(99)];
    let made = "claude-code:one agent files:1 tool-commit";
    let marked = "claude-code:one agent env:claude-code files:1 tool-commit";
    let cases: [(&[&str], &str); 3] = [(&[], made), (&["claude-code"], marked), (&[ONE], marked)];
    for (markers, all) in cases {
        let one = || Case::new(markers).with(ONE, &edits, Open);
        for case in [
            one().with(TWO, &behind, Open),
            one().without_facts(TWO, Unread),
        ] {
            let (early, is_early) = case.decide_at(105 + DAY);
            assert!(is_early && early != [all], "{markers:?}");
            assert_eq!(case.decide_at(106 + DAY), (vec![all.to_string()], false));
        }
    }
}

// REQ-LINK-008 (DECISIONS D33): a session of which only the name is known has the marker that names it.
#[test]
fn a_named_session_without_facts_is_linked() {
    let case = Case::new(&[ONE]).without_facts(ONE, Presence::Open);
    let link = "claude-code:one agent env:claude-code".to_string();
    assert_eq!(case.decide(), (vec![link], false));
}

// REQ-NFR-004: Git is asked for the paths that a session edited in this worktree, and for no others.
#[test]
fn the_paths_to_ask_for_are_the_edited_ones() {
    let one = facts(&[
        edit(1, "src/a.rs"),
        edit(2, "src/a.rs"),
        edit(3, "./b.rs"),
        edit(4, "trees/side/c.rs"),
        edit(5, "../other/d.rs"),
        edit(6, ""),
    ]);
    let two = facts(&[edit(1, "e.rs")]);
    let member = |facts| Member {
        facts,
        presence: Presence::Closed,
    };
    let members: BTreeMap<SessionKey, Member<'_>> = [
        (key(ONE), member(Some(&one))),
        (key(TWO), member(Some(&two))),
        (key("codex:three"), member(None)),
    ]
    .into();
    let commit = commit(5, &commit_id('a', 1), &[]);
    let worktrees = [path(HERE), path("/work/project/trees/side")];
    let asked = paths(&commit, &worktrees, &members);
    let expected = ["b.rs", "e.rs", "src/a.rs"].map(str::to_string);
    assert_eq!(asked, BTreeSet::from(expected));
}

fn link(evidence: &[Evidence], at: u64) -> Link {
    let kind = match evidence {
        [Evidence::Files(_)] | [Evidence::Files(_), Evidence::Scan] => LinkKind::Assisted,
        _ => LinkKind::Agent,
    };
    let (commit, evidence) = (commit_id('a', 1), evidence.to_vec());
    Link::new(commit, key(ONE), kind, evidence, None, vec![], time(at)).unwrap()
}

fn ledger(links: &[Link]) -> Ledger {
    let mut ledger = Ledger::new();
    for link in links {
        ledger.insert(Record::new(Body::Link(link.clone())).unwrap());
    }
    ledger
}

// REQ-LINK-004 (ARCHITECTURE section 4.3)
#[test]
fn a_link_that_the_ledger_has_is_not_added() {
    let files = link(&[Evidence::Files(1)], 5);
    let tool = link(&[Evidence::Files(1), Evidence::ToolCommit], 5);
    let later = link(&[Evidence::Files(1)], 6);
    let added = |links: &[Link], ledger: &Ledger| to_add(links, ledger).unwrap().len();
    let both = [files.clone(), tool.clone()];
    assert_eq!(added(&both, &Ledger::new()), 2);
    assert_eq!(added(&both, &ledger(std::slice::from_ref(&files))), 1);
    assert_eq!(added(&[later], &ledger(&[files])), 0);
    // Of a withdrawn pair a hook records nothing (FORMATS section 3.2).
    let mut withdrawn = Ledger::new();
    let void = Void::new(commit_id('a', 1), key(ONE), time(1));
    withdrawn.insert(Record::new(Body::Void(void)).unwrap());
    assert_eq!(added(&[tool], &withdrawn), 0);
}
