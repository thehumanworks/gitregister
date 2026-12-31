//! What a scan decides as functions of values (ARCHITECTURE section 5.10): the sessions of a commit, what the ledger says already, and
//! what is news.

use std::collections::BTreeMap;

use register_core::capture::{
    Captured, Decision, Known, Limits, Rules, Settings, Source, Writing, decide, prepare,
};
use register_core::drain::round::Stock;
use register_core::drain::{History, Looked, Parsed, Presence, SessionFacts, Tried};
use register_core::ids::{SessionKey, SnapshotId};
use register_core::json;
use register_core::ledger::Ledger;
use register_core::record::{Body, Evidence, Link, LinkKind, Record, Rewrite, Void};
use register_core::scan::{
    Notes, at_work, can_be_of, decide_as_scan, is_inside, members, news, plan_captures,
};

use crate::commits::{facts, facts_under, shown};
use crate::events::{DAY, HERE, ONE, TWO, commit, commit_id, key, name, path, time};
use crate::format::{FORMAT, call, edit, edit_at, header, moment, read_for_capture};
use crate::world::say;

const MONTH: u64 = 30 * DAY;

// REQ-CAPTURE-007: a directory whose name begins the same is another one.
#[test]
fn a_place_is_inside_by_its_steps() {
    let worktrees = ["/x/proj".to_string(), "/y".to_string()];
    for (path, expected) in [
        ("/x/proj", true),
        ("/x/proj/", true),
        ("/x/proj/src/a.rs", true),
        ("/y/z", true),
        ("/x/proj-other", false),
        ("/x/proj-other/a.rs", false),
        ("/x", false),
        ("/", false),
        ("x/proj", false),
        ("", false),
    ] {
        assert_eq!(is_inside(path, &worktrees), expected, "{path:?}");
    }
    assert!(!is_inside("/x/proj", &[]));
}

// REQ-LINK-008: it began not later than the commit, and it said its last thing not more than 30 days before.
#[test]
fn a_session_can_be_of_a_commit_by_its_times() {
    let at = time(100 + MONTH);
    for (first, last, expected) in [
        (Some(1), Some(100), true),
        (Some(1), Some(99), false),
        (Some(100 + MONTH), Some(200 + MONTH), true),
        (Some(101 + MONTH), Some(200 + MONTH), false),
        (None, None, true),
        (None, Some(99), false),
        (Some(101 + MONTH), None, false),
    ] {
        let found = can_be_of(first.map(time), last.map(time), at);
        assert_eq!(found, expected, "{first:?} {last:?}");
    }
    // The last time that there is is not too much.
    let far = time(register_kernel::limits::MAX_TIME);
    assert!(can_be_of(None, Some(far), far));
}

fn stored(sessions: &[(&str, &[String])]) -> BTreeMap<SessionKey, SessionFacts> {
    let one = |(session, lines): &(&str, &[String])| (key(session), facts(lines));
    sessions.iter().map(one).collect()
}

/// The members of a commit at 100, each with its presence and whether something is known of it.
fn chosen(
    stored: &BTreeMap<SessionKey, SessionFacts>,
    open: &[&str],
    named: &[&str],
) -> Vec<(String, Presence, bool)> {
    let of = commit(100, &commit_id('a', 1), &[]);
    let keys = |of: &[&str]| of.iter().map(|one| key(one)).collect::<Vec<_>>();
    let at_work = at_work(&of.worktree, &[path(HERE)], stored);
    let found = members(of.at, &at_work, stored, &keys(open), &keys(named));
    let one = |(session, member): (&SessionKey, &register_core::drain::Member<'_>)| {
        let name = session.as_str().to_string();
        (name, member.presence, member.facts.is_some())
    };
    found.iter().map(one).collect()
}

// REQ-LINK-008: those that wrote a file or ran a command in the worktree, those that are open there, whether the store has them or not,
// and those that a marker names, of which nothing need be known: the marker must not count for another session then.
#[test]
fn the_sessions_of_a_commit_are_those_that_were_at_work_there() {
    let (wrote, ran) = ([edit(90, "src/a.rs")], [call(90, Some((91, "ok")), "make")]);
    let (idle, away) = ([moment(90)], [edit_at(90, "/other/a.rs")]);
    let late = [moment(1), edit(101, "src/a.rs"), moment(101)];
    let one = |lines: &[String]| stored(&[(ONE, lines)]);
    let is = |presence, has_facts| vec![(ONE.to_string(), presence, has_facts)];
    let (closed, none) = (is(Presence::Closed, true), Vec::new());
    assert_eq!(chosen(&one(&wrote), &[], &[]), closed);
    assert_eq!(chosen(&one(&ran), &[], &[]), closed);
    assert_eq!(chosen(&one(&late), &[], &[]), closed);
    assert_eq!(chosen(&one(&idle), &[], &[]), none);
    assert_eq!(chosen(&one(&away), &[], &[]), none);
    assert_eq!(chosen(&one(&away), &[], &[ONE]), closed);
    assert_eq!(chosen(&one(&idle), &[ONE], &[]), is(Presence::Open, true));
    assert_eq!(chosen(&one(&wrote), &[ONE], &[]), is(Presence::Open, true));
    assert_eq!(
        chosen(&stored(&[]), &[ONE], &[]),
        is(Presence::Unread, false)
    );
    let named = |session: &str, has_facts| (session.to_string(), Presence::Closed, has_facts);
    assert_eq!(chosen(&stored(&[]), &[], &[TWO]), [named(TWO, false)]);
    let both = [named(ONE, true), named(TWO, false)];
    assert_eq!(chosen(&one(&wrote), &[], &[TWO]), both);
    // It began after the commit.
    assert_eq!(chosen(&one(&[edit(101, "src/a.rs")]), &[], &[]), none);
}

// REQ-LINK-008, REQ-CAPTURE-010 (ARCHITECTURE section 5.2): a marker without a name goes to the root of the family that was at work,
// also when only those that it started did anything in the worktree, whether the store has it or not.
#[test]
fn a_marker_without_a_name_goes_to_the_root_of_the_family() {
    let [top, middle, low, other] =
        ["top", "middle", "low", "other"].map(|name| format!("claude-code:{name}"));
    // The second edit shows that it still worked here when the commit was made.
    let wrote = [edit(90, "src/a.rs"), edit(101, "src/b.rs")];
    let idle = [moment(80), moment(101)];
    let of = |parent: Option<&str>, lines: &[String]| facts_under(parent, lines);
    let family = |has_top: bool| {
        let mut all = BTreeMap::from([
            (key(&middle), of(Some(&top), &idle)),
            (key(&low), of(Some(&middle), &wrote)),
            (key(&other), of(Some(&middle), &wrote)),
        ]);
        if has_top {
            all.insert(key(&top), of(None, &idle));
        }
        all
    };
    let expected = vec![
        format!("{low} assisted files:1 scan"),
        format!("{other} assisted files:1 scan"),
        format!("{top} agent env:claude-code"),
    ];
    for has_top in [true, false] {
        let found = decided(true, &["claude-code"], &family(has_top), &[]);
        assert_eq!(found, (expected.clone(), false), "{has_top}");
    }
    // One of another program is not above it, and a circle has no top.
    let codex = of(Some("codex:x"), &wrote);
    let (links, _) = decided(true, &["claude-code"], &[(key(&low), codex)].into(), &[]);
    assert_eq!(links, [format!("{low} agent env:claude-code files:1")]);
    let circle = [
        (key(&low), of(Some(&middle), &wrote)),
        (key(&middle), of(Some(&low), &idle)),
    ];
    decided(true, &["claude-code"], &circle.into(), &[]);
}

// REQ-NFR-004: of those that were at work the 64 whose last entry is the latest, and the others all the same.
#[test]
fn there_are_64_that_were_at_work() {
    let names: Vec<String> = (0..70).map(|n| format!("claude-code:s{n:02}")).collect();
    let lines: Vec<Vec<String>> = (0..70)
        .map(|n| vec![edit(1, "src/a.rs"), moment(10 + n)])
        .collect();
    let all: Vec<(&str, &[String])> = names
        .iter()
        .zip(&lines)
        .map(|(name, lines)| (name.as_str(), &lines[..]))
        .collect();
    let all = stored(&all);
    let found = chosen(&all, &[&names[0]], &[&names[1]]);
    let expected: Vec<&String> = names[..2].iter().chain(&names[6..]).collect();
    let found: Vec<&String> = found.iter().map(|(name, _, _)| name).collect();
    assert_eq!(found, expected);
}

/// The links that a scan finds for a commit at 100 that changed `src/a.rs`, in words, and whether it is early.
fn decided(
    is_queued: bool,
    markers: &[&str],
    stored: &BTreeMap<SessionKey, SessionFacts>,
    open: &[SessionKey],
) -> (Vec<String>, bool) {
    let of = commit(100, &commit_id('a', 1), markers);
    let history = History {
        time: time(100),
        changed: [(b"src/a.rs".to_vec(), None)].into(),
    };
    let here = [path(HERE)];
    let at_work = at_work(&of.worktree, &here, stored);
    let members = members(of.at, &at_work, stored, open, &of.markers.sessions());
    let decided = decide_as_scan(&of, is_queued, &history, &here, &members, time(105)).unwrap();
    (decided.links.iter().map(say).collect(), decided.is_early)
}

// REQ-LINK-007, REQ-LINK-008 (FORMATS section 3.1): every link says that a scan found it, but for one that rests on a marker, which only
// the event of a hook has. The words of a command alone wait for the open sessions here too.
#[test]
fn a_scan_says_that_it_was_one() {
    let wrote = [edit(90, "src/a.rs"), moment(101)];
    let made = [call(99, Some((101, &shown())), "make"), moment(101)];
    let words = [call(99, Some((101, "ok")), "git commit"), moment(102)];
    let one = |lines: &[String]| stored(&[(ONE, lines)]);
    let with = |tags: &str| (vec![format!("{ONE} {tags}")], false);
    let files = with("assisted files:1 scan");
    assert_eq!(decided(false, &[], &one(&wrote), &[]), files);
    assert_eq!(
        decided(false, &[], &one(&made), &[]),
        with("agent scan tool-commit")
    );
    assert_eq!(
        decided(false, &[], &one(&words), &[]),
        with("agent scan tool-commit")
    );
    // The markers of an event count while it waits, and there are none without one.
    assert_eq!(decided(false, &[ONE], &one(&wrote), &[]), files);
    assert_eq!(
        decided(true, &[ONE], &one(&wrote), &[]),
        with("agent env:claude-code files:1")
    );
    assert_eq!(decided(true, &[], &one(&wrote), &[]), files);
    // One that names a session of which nothing is known says nothing for the session whose call made the commit.
    let (links, _) = decided(true, &[TWO], &one(&made), &[]);
    let of_named = format!("{TWO} agent env:claude-code");
    assert_eq!(links, [format!("{ONE} agent scan tool-commit"), of_named]);
    // Another session is open, and nobody knows what it did.
    let two = [key(TWO)];
    let early = |links: (Vec<String>, bool)| (links.0, true);
    assert_eq!(decided(false, &[], &one(&words), &two), (vec![], true));
    assert_eq!(
        decided(false, &[], &one(&made), &two),
        early(with("agent scan tool-commit"))
    );
    assert_eq!(decided(false, &[], &one(&wrote), &two), early(files));
}

fn link(session: &str, kind: LinkKind, evidence: &[Evidence], at: u64) -> Link {
    let (commit, session) = (commit_id('a', 1), key(session));
    Link::new(
        commit,
        session,
        kind,
        evidence.to_vec(),
        None,
        Vec::new(),
        time(at),
    )
    .unwrap()
}

// REQ-LINK-008, REQ-LINK-009 (packet M3-7b, decision 5): each rule about what is not written again, and what is.
#[test]
fn a_scan_adds_only_what_the_ledger_does_not_say() {
    use Evidence::{Files, Scan, ToolCommit};
    use LinkKind::{Agent, Assisted};
    let by = |kind, evidence: &[Evidence]| link(ONE, kind, evidence, 100);
    let made = by(Agent, &[ToolCommit]);
    let made_more = by(Agent, &[Files(1), ToolCommit]);
    let wrote = by(Assisted, &[Files(1)]);
    let found_made = by(Agent, &[Scan, ToolCommit]);
    let found_more = by(Agent, &[Files(1), Scan, ToolCommit]);
    let found_wrote = by(Assisted, &[Files(1), Scan]);
    let found_two = by(Assisted, &[Files(2), Scan]);
    let of_two = link(TWO, Agent, &[ToolCommit], 100);
    let from = Some(commit_id('b', 1));
    let copied = Link::new(
        commit_id('a', 1),
        key(ONE),
        LinkKind::Rewritten,
        vec![Evidence::Rewrite(Rewrite::Amend)],
        from,
        Vec::new(),
        time(100),
    );
    let copied = copied.unwrap();
    for (note, ledger, new, is_added) in [
        ("nothing is known", None, &found_made, true),
        ("the hooks know it", Some(&made), &found_made, false),
        ("a scan knew it", Some(&found_made), &found_made, false),
        ("they know more", Some(&made_more), &found_made, false),
        ("they know less", Some(&made), &found_more, true),
        ("it made it", Some(&made), &found_wrote, false),
        (
            "a scan knew the maker",
            Some(&found_made),
            &found_wrote,
            false,
        ),
        ("it wrote the file", Some(&wrote), &found_wrote, false),
        ("it wrote one file", Some(&wrote), &found_two, true),
        ("it only wrote", Some(&wrote), &found_made, true),
        ("another one made it", Some(&of_two), &found_wrote, true),
        ("another one made it too", Some(&of_two), &found_made, true),
        ("a copy is no observation", Some(&copied), &found_made, true),
        ("nor of a file", Some(&copied), &found_wrote, true),
    ] {
        let mut known = Ledger::new();
        if let Some(link) = ledger {
            known.insert(Record::new(Body::Link(link.clone())).unwrap());
        }
        let added = news(vec![new.clone()], &known).unwrap();
        assert_eq!(added.len(), usize::from(is_added), "{note}");
        // With a void of the pair nothing is written, and one of another session is no matter.
        for (session, is_held) in [(ONE, true), (TWO, false)] {
            let mut known = known.clone();
            let void = Void::new(commit_id('a', 1), key(session), time(1));
            known.insert(Record::new(Body::Void(void)).unwrap());
            let added = news(vec![new.clone()], &known).unwrap();
            assert_eq!(added.len(), usize::from(is_added && !is_held), "{note}");
        }
    }
}

// REQ-LINK-005 (ARCHITECTURE section 5.1): news makes every commit that waits undecided, and leaves the rest of the file as it is.
#[test]
fn news_makes_the_commits_undecided() {
    let read = |decided: &str| {
        let text = format!(
            "{{\"decided\":[{decided}],\"events\":{{\"{}\":2}},\"t\":\"tried\",\"v\":1}}",
            name(1)
        );
        match Tried::parse(text.as_bytes()).unwrap() {
            Parsed::Known(tried) => tried,
            Parsed::Newer => panic!("{text}"),
        }
    };
    let notes = |tried: Tried| tried.with_unreached([(name(3), time(70))].into());
    let none = notes(read(""));
    assert_eq!(none.with_news(), None);
    assert_eq!(Tried::new().with_news(), None);
    let waits = notes(read(&format!("\"{}\",\"{}\"", name(2), name(3))));
    assert!(waits.is_decided(&name(2)));
    assert_eq!(waits.with_news(), Some(none));
}

/// What a look at the transcript of a session gives when the store has nothing, with its stock.
fn looks<T>(session: &str, does: impl FnOnce(&SessionKey, &Writing, Stock<'_>) -> T) -> T {
    let session = key(session);
    let text = header(session.as_str(), None) + &moment(90);
    let rules = Rules::new(&[], &[], "").unwrap();
    let source = Source {
        path: "/home/me/a.jsonl",
        bytes: text.as_bytes(),
        size: text.len() as u64,
        parts: &[],
        modified: time(95),
        settled: Some(95),
        format: FORMAT,
        session: &session,
        directory: None,
        is_outside: false,
    };
    let settings = Settings {
        rules: &rules,
        limits: Limits {
            bytes: 4000,
            lines: 1000,
            line: json::Limits::TRANSCRIPT_LINE,
        },
        worktrees: &[HERE.to_string()],
    };
    let prepared = prepare(source, &settings, read_for_capture).unwrap();
    let known = Known {
        state: None,
        local: &[],
        captured: None,
    };
    let Decision::Write(writing) = decide(&prepared, &known, &[]).unwrap() else {
        panic!("it is new");
    };
    let stock = Stock {
        prepared: &prepared,
        old: None,
        kept: Vec::new(),
    };
    does(&session, &writing, stock)
}

// REQ-CAPTURE-006: each capture is in the plan, and one that cannot be is left out alone.
#[test]
fn one_capture_that_cannot_be_stored_keeps_no_other_back() {
    looks(ONE, |one, writing, stock| {
        looks(TWO, |two, other, of_two| {
            let captures = || [(one, writing), (two, other)].into();
            let both = [(one.clone(), stock.clone()), (two.clone(), of_two.clone())];
            // One without a stock, and one whose stock is that of another session.
            let missing = [(one.clone(), stock.clone())];
            let wrong = [(one.clone(), stock.clone()), (two.clone(), stock)];
            for (stock, expected) in [
                (Vec::from(both), vec![one, two]),
                (missing.into(), vec![one]),
                (wrong.into(), vec![one]),
                (Vec::new(), vec![]),
            ] {
                let stock = stock.into_iter().collect();
                let (plan, stored) = plan_captures(None, time(100), captures(), &stock);
                assert_eq!(stored.into_keys().collect::<Vec<_>>(), expected);
                assert_eq!(plan.session_refs().count(), expected.len());
                assert_eq!(plan.files().count(), expected.len());
                assert_eq!(plan.is_empty(), expected.is_empty());
            }
        });
    });
}

// REQ-LINK-005 (packet M3-7b, decision 3): a capture is news when `captured/` named another snapshot, or none.
#[test]
fn news_is_what_captured_did_not_name() {
    looks(ONE, |_, writing, _| {
        let facts = facts(&[moment(90)]);
        let id = |digit: &str| SnapshotId::new(&digit.repeat(64)).unwrap();
        let captured = Captured {
            snapshot: id("a"),
            ..writing.captured.clone()
        };
        let unchanged = |captured: Option<&Captured>| Decision::Unchanged {
            snapshot: id("a"),
            captured: captured.cloned(),
        };
        let write = || Decision::Write(Box::new(writing.clone()));
        let own = Some(writing.captured.snapshot.clone());
        // (what was decided, what `captured/` named, whether there is something to say, whether that is news)
        for (decision, before, expected) in [
            (write(), None, Some((true, true))),
            (write(), Some(id("a")), Some((true, true))),
            (write(), own, Some((true, false))),
            (unchanged(Some(&captured)), None, Some((true, true))),
            (
                unchanged(Some(&captured)),
                Some(id("b")),
                Some((true, true)),
            ),
            (
                unchanged(Some(&captured)),
                Some(id("a")),
                Some((true, false)),
            ),
            (unchanged(None), Some(id("a")), Some((false, false))),
            (Decision::Known { snapshot: id("a") }, None, None),
            (Decision::Purged, None, None),
        ] {
            let note = format!("{decision:?} {before:?}");
            let looked = Looked::Read {
                decision,
                facts: facts.clone(),
                before,
            };
            let found = Notes::of(&looked);
            let found = found.map(|notes| (notes.captured.is_some(), notes.is_news));
            assert_eq!(found, expected, "{note}");
        }
        for looked in [Looked::Purged, Looked::Paused, Looked::NoRoom] {
            assert!(Notes::of(&looked).is_none());
        }
        assert!(Notes::of(&Looked::AsCaptured(facts)).is_none());
    });
}
